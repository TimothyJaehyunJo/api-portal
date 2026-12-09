use anyhow::{Context, Result};
use chrono::Utc;
use dashmap::DashSet;
use regex::Regex;
use sqlx::PgPool;
use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::{Cursor, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};
use sysinfo::{Pid, ProcessRefreshKind, System};
use tokio::sync::Mutex;
use tracing::{error, info};
use uuid::Uuid;
use walkdir::WalkDir;
use zip::ZipArchive;

use crate::balancer::{
    LbStrategy, LoadBalancerRegistry, PodEndpoint, RateLimitRule, RateLimiterRegistry,
};
use crate::config::Config;
use crate::models::{DeploymentRow, PodRow, ServiceResponse, ServiceRow};
use crate::port_hooks::ensure_hooks_ready;

pub struct PodManager {
    pub cfg: Config,
    pub pool: PgPool,
    pub lb: Arc<LoadBalancerRegistry>,
    pub rl: Arc<RateLimiterRegistry>,
    pub http_client: reqwest::Client,
    reserved_ports: DashSet<u16>,
    service_locks: dashmap::DashMap<String, Arc<Mutex<()>>>,
}

impl PodManager {
    pub fn new(
        cfg: Config,
        pool: PgPool,
        lb: Arc<LoadBalancerRegistry>,
        rl: Arc<RateLimiterRegistry>,
    ) -> Self {
        let http_client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .connect_timeout(Duration::from_secs(5))
            .build()
            .expect("reqwest client");

        Self {
            cfg,
            pool,
            lb,
            rl,
            http_client,
            reserved_ports: DashSet::new(),
            service_locks: dashmap::DashMap::new(),
        }
    }

    fn get_lock(&self, service_id: &str) -> Arc<Mutex<()>> {
        self.service_locks
            .entry(service_id.to_string())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }

    fn allocate_port(&self) -> Result<u16> {
        for port in self.cfg.pod_port_min..=self.cfg.pod_port_max {
            if self.reserved_ports.contains(&port) {
                continue;
            }
            if TcpListener::bind(("127.0.0.1", port)).is_ok() {
                self.reserved_ports.insert(port);
                return Ok(port);
            }
        }
        anyhow::bail!("사용 가능한 Pod 포트가 없습니다 ({}..{})", self.cfg.pod_port_min, self.cfg.pod_port_max);
    }

    fn release_port(&self, port: u16) {
        self.reserved_ports.remove(&port);
    }

    pub fn detect_runtime(filename: &str) -> Option<&'static str> {
        let lower = filename.to_lowercase();
        if lower.ends_with(".py") {
            Some("python")
        } else if lower.ends_with(".js") || lower.ends_with(".mjs") || lower.ends_with(".cjs") {
            Some("nodejs")
        } else if lower.ends_with(".java") || lower.ends_with(".jar") {
            Some("java")
        } else {
            None
        }
    }

    pub fn slugify(input: &str) -> String {
        let re_non_alnum = Regex::new(r"[^a-z0-9\-_]+").unwrap();
        let re_dash = Regex::new(r"-+").unwrap();
        let lower = input.trim().to_lowercase().replace(' ', "-");
        let cleaned = re_non_alnum.replace_all(&lower, "-");
        let collapsed = re_dash.replace_all(&cleaned, "-");
        let trimmed = collapsed.trim_matches('-').to_string();
        if trimmed.is_empty() {
            format!("svc-{}", Utc::now().timestamp())
        } else {
            trimmed
        }
    }

    fn terminate_pid_tree(pid: u32) {
        #[cfg(windows)]
        {
            let _ = Command::new("taskkill.exe")
                .args(["/PID", &pid.to_string(), "/T", "/F"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        #[cfg(not(windows))]
        {
            let _ = Command::new("kill")
                .args(["-TERM", &pid.to_string()])
                .status();
        }
    }

    pub async fn sync_on_startup(&self) -> Result<()> {
        // Load all services into RateLimiter & LoadBalancer registries
        let services: Vec<ServiceRow> = sqlx::query_as("SELECT * FROM services ORDER BY created_at ASC")
            .fetch_all(&self.pool)
            .await?;

        for svc in services {
            self.rl.set_rule(
                &svc.id,
                RateLimitRule {
                    enabled: svc.rate_limit_enabled,
                    rps: svc.rate_limit_rps,
                    burst: svc.rate_limit_burst.max(0) as u32,
                    key_scope: svc.rate_limit_key.clone(),
                },
            );

            if svc.status == "RUNNING" {
                // Clean up stale pod processes from previous run and auto-resume N isolated pods
                let old_pods: Vec<PodRow> = sqlx::query_as(
                    "SELECT * FROM pods WHERE service_id = $1 AND status = 'RUNNING'",
                )
                .bind(&svc.id)
                .fetch_all(&self.pool)
                .await?;

                for p in old_pods {
                    if let Some(pid) = p.pid {
                        Self::terminate_pid_tree(pid as u32);
                    }
                    let _ = sqlx::query("UPDATE pods SET status = 'STOPPED', pid = NULL, stopped_at = NOW() WHERE id = $1")
                        .bind(&p.id)
                        .execute(&self.pool)
                        .await;
                }

                info!("Auto-resuming service '{}' ({} pods)...", svc.slug, svc.replicas);
                if let Err(err) = self.start_service_internal(&svc.id).await {
                    error!("Failed to auto-resume '{}': {}", svc.slug, err);
                }
            }
        }
        Ok(())
    }

    pub async fn shutdown_all_pods(&self) {
        let running_pods: Vec<PodRow> = match sqlx::query_as("SELECT * FROM pods WHERE status = 'RUNNING'")
            .fetch_all(&self.pool)
            .await
        {
            Ok(v) => v,
            Err(_) => return,
        };
        for p in running_pods {
            if let Some(pid) = p.pid {
                Self::terminate_pid_tree(pid as u32);
            }
            self.release_port(p.port as u16);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn create_and_deploy(
        &self,
        name: String,
        runtime: String,
        filename: String,
        raw_bytes: Vec<u8>,
        description: String,
        health_path: String,
        entrypoint: Option<String>,
        custom_slug: Option<String>,
        replicas: i32,
        lb_strategy: String,
        rate_limit_enabled: bool,
        rate_limit_rps: f64,
        rate_limit_burst: i32,
        rate_limit_key: String,
        auto_start: bool,
    ) -> Result<ServiceResponse> {
        let base_slug = Self::slugify(custom_slug.as_deref().unwrap_or(&name));
        let mut slug = base_slug.clone();
        let mut suffix = 2;
        loop {
            let exists: Option<(String,)> = sqlx::query_as("SELECT id FROM services WHERE slug = $1")
                .bind(&slug)
                .fetch_optional(&self.pool)
                .await?;
            if exists.is_none() {
                break;
            }
            slug = format!("{}-{}", base_slug, suffix);
            suffix += 1;
        }

        let service_id = Uuid::new_v4().to_string();
        let replicas = replicas.clamp(1, 16);
        let norm_health = if health_path.starts_with('/') {
            health_path
        } else {
            format!("/{}", health_path)
        };
        let strategy = LbStrategy::parse(&lb_strategy).as_str().to_string();

        sqlx::query(
            r#"
            INSERT INTO services (
                id, name, slug, description, runtime, entrypoint, health_path,
                status, active_version, replicas, lb_strategy,
                rate_limit_enabled, rate_limit_rps, rate_limit_burst, rate_limit_key
            ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 0, $9, $10, $11, $12, $13, $14)
            "#,
        )
        .bind(&service_id)
        .bind(name.trim())
        .bind(&slug)
        .bind(description.trim())
        .bind(&runtime)
        .bind(entrypoint.as_deref().unwrap_or(&filename))
        .bind(&norm_health)
        .bind(if auto_start { "DEPLOYING" } else { "STOPPED" })
        .bind(replicas)
        .bind(&strategy)
        .bind(rate_limit_enabled)
        .bind(rate_limit_rps)
        .bind(rate_limit_burst)
        .bind(&rate_limit_key)
        .execute(&self.pool)
        .await?;

        self.rl.set_rule(
            &service_id,
            RateLimitRule {
                enabled: rate_limit_enabled,
                rps: rate_limit_rps,
                burst: rate_limit_burst.max(0) as u32,
                key_scope: rate_limit_key,
            },
        );

        self.deploy_version(&service_id, &filename, raw_bytes, entrypoint.as_deref(), auto_start)
            .await?;

        self.get_service_response(&service_id).await
    }

    pub async fn deploy_version(
        &self,
        service_id: &str,
        filename: &str,
        raw_bytes: Vec<u8>,
        explicit_entrypoint: Option<&str>,
        start_instance: bool,
    ) -> Result<DeploymentRow> {
        let lock = self.get_lock(service_id);
        let _guard = lock.lock().await;

        let svc: ServiceRow = sqlx::query_as("SELECT * FROM services WHERE id = $1")
            .bind(service_id)
            .fetch_one(&self.pool)
            .await?;

        let max_ver: Option<(Option<i32>,)> =
            sqlx::query_as("SELECT MAX(version) FROM deployments WHERE service_id = $1")
                .bind(service_id)
                .fetch_optional(&self.pool)
                .await?;
        let next_version = max_ver.and_then(|r| r.0).unwrap_or(0).max(svc.active_version) + 1;

        let deployment_id = Uuid::new_v4().to_string();
        let safe_filename = Path::new(filename)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "source".to_string());

        // Prepare Pod-0 first to resolve entrypoint & validate build/compile before spinning N pods
        let pod0_dir = self
            .cfg
            .pods_dir
            .join(&svc.id)
            .join(format!("v{}", next_version))
            .join("pod-0");

        let resolved_entry = Self::prepare_pod_workspace(
            &pod0_dir,
            &safe_filename,
            &raw_bytes,
            &svc.runtime,
            explicit_entrypoint,
        )?;

        sqlx::query(
            r#"
            INSERT INTO deployments (id, service_id, version, filename, entrypoint, artifact_bytes, status, build_log)
            VALUES ($1, $2, $3, $4, $5, $6, 'BUILDING', '')
            "#,
        )
        .bind(&deployment_id)
        .bind(&svc.id)
        .bind(next_version)
        .bind(&safe_filename)
        .bind(&resolved_entry)
        .bind(&raw_bytes)
        .execute(&self.pool)
        .await?;

        let was_running = svc.status == "RUNNING";
        let old_pods: Vec<PodRow> = sqlx::query_as(
            "SELECT * FROM pods WHERE service_id = $1 AND status = 'RUNNING'",
        )
        .bind(&svc.id)
        .fetch_all(&self.pool)
        .await?;

        if !start_instance && !was_running {
            sqlx::query("UPDATE deployments SET status = 'STOPPED' WHERE id = $1")
                .bind(&deployment_id)
                .execute(&self.pool)
                .await?;
            sqlx::query(
                "UPDATE services SET entrypoint = $1, active_version = $2, active_deployment_id = $3, status = 'STOPPED', updated_at = NOW() WHERE id = $4",
            )
            .bind(&resolved_entry)
            .bind(next_version)
            .bind(&deployment_id)
            .bind(&svc.id)
            .execute(&self.pool)
            .await?;

            let dep: DeploymentRow = sqlx::query_as(
                "SELECT id, service_id, version, filename, entrypoint, status, build_log, created_at, activated_at, stopped_at FROM deployments WHERE id = $1",
            )
            .bind(&deployment_id)
            .fetch_one(&self.pool)
            .await?;
            return Ok(dep);
        }

        // Launch N isolated Green Pods!
        let target_replicas = svc.replicas.clamp(1, 16);
        let mut spawned_pods: Vec<(PodRow, Arc<PodEndpoint>)> = Vec::new();
        let mut combined_build_log = String::new();

        for pod_idx in 0..target_replicas {
            match self
                .spawn_single_pod(
                    &svc,
                    &deployment_id,
                    next_version,
                    pod_idx,
                    target_replicas,
                    &safe_filename,
                    &raw_bytes,
                    &resolved_entry,
                )
                .await
            {
                Ok((pod_row, endpoint, build_log)) => {
                    if pod_idx == 0 {
                        combined_build_log = build_log;
                    }
                    spawned_pods.push((pod_row, endpoint));
                }
                Err(err) => {
                    // Rollback any newly started green pods on failure; old blue pods remain live!
                    for (p, _) in spawned_pods {
                        if let Some(pid) = p.pid {
                            Self::terminate_pid_tree(pid as u32);
                        }
                        self.release_port(p.port as u16);
                        let _ = sqlx::query("UPDATE pods SET status = 'FAILED', stopped_at = NOW() WHERE id = $1")
                            .bind(&p.id)
                            .execute(&self.pool)
                            .await;
                    }
                    let err_msg = format!("[ERROR] Pod-{} 기동 실패: {}", pod_idx, err);
                    let _ = sqlx::query("UPDATE deployments SET status = 'FAILED', build_log = $1 WHERE id = $2")
                        .bind(format!("{}\n{}", combined_build_log, err_msg))
                        .bind(&deployment_id)
                        .execute(&self.pool)
                        .await;
                    if !was_running {
                        let _ = sqlx::query("UPDATE services SET status = 'ERROR', is_healthy = FALSE, last_error = $1 WHERE id = $2")
                            .bind(&err_msg)
                            .bind(&svc.id)
                            .execute(&self.pool)
                            .await;
                    }
                    return Err(err);
                }
            }
        }

        // ATOMIC LOAD BALANCER POOL CUTOVER (Blue Pods -> Green Pods)
        let pool_handle = self.lb.get_or_create(&svc.id, &svc.slug, &svc.lb_strategy);
        let endpoints: Vec<Arc<PodEndpoint>> = spawned_pods.iter().map(|(_, ep)| ep.clone()).collect();
        pool_handle.replace_pods(endpoints);

        // Update PostgreSQL registry atomically
        sqlx::query("UPDATE deployments SET status = 'REPLACED', stopped_at = NOW() WHERE service_id = $1 AND id != $2 AND status = 'ACTIVE'")
            .bind(&svc.id)
            .bind(&deployment_id)
            .execute(&self.pool)
            .await?;

        sqlx::query("UPDATE deployments SET status = 'ACTIVE', activated_at = NOW(), build_log = $1 WHERE id = $2")
            .bind(&combined_build_log)
            .bind(&deployment_id)
            .execute(&self.pool)
            .await?;

        let avg_lat: Option<f64> = spawned_pods
            .first()
            .and_then(|(p, _)| p.last_latency_ms);

        sqlx::query(
            r#"
            UPDATE services SET
                entrypoint = $1,
                active_version = $2,
                active_deployment_id = $3,
                status = 'RUNNING',
                is_healthy = TRUE,
                last_latency_ms = $4,
                last_checked_at = NOW(),
                last_error = NULL,
                started_at = COALESCE(started_at, NOW()),
                updated_at = NOW()
            WHERE id = $5
            "#,
        )
        .bind(&resolved_entry)
        .bind(next_version)
        .bind(&deployment_id)
        .bind(avg_lat)
        .bind(&svc.id)
        .execute(&self.pool)
        .await?;

        // Drain and retire old Blue Pods in background
        self.drain_and_retire_pods(old_pods, "REPLACED");

        info!(
            "Deployed '{}' v{} across {} isolated Pods (hot_swap={})",
            svc.slug, next_version, target_replicas, was_running
        );

        let dep: DeploymentRow = sqlx::query_as(
            "SELECT id, service_id, version, filename, entrypoint, status, build_log, created_at, activated_at, stopped_at FROM deployments WHERE id = $1",
        )
        .bind(&deployment_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(dep)
    }

    #[allow(clippy::too_many_arguments)]
    async fn spawn_single_pod(
        &self,
        svc: &ServiceRow,
        deployment_id: &str,
        version: i32,
        pod_index: i32,
        total_replicas: i32,
        filename: &str,
        raw_bytes: &[u8],
        entrypoint: &str,
    ) -> Result<(PodRow, Arc<PodEndpoint>, String)> {
        let pod_id = Uuid::new_v4().to_string();
        let pod_name = format!("{}-v{}-pod-{}", svc.slug, version, pod_index);
        let pod_dir = self
            .cfg
            .pods_dir
            .join(&svc.id)
            .join(format!("v{}", version))
            .join(format!("pod-{}", pod_index));
        let pod_tmp_dir = pod_dir.join(".tmp");
        std::fs::create_dir_all(&pod_tmp_dir)?;

        // Copy / extract fresh isolated source files into this Pod's private workspace
        Self::prepare_pod_workspace(
            &pod_dir,
            filename,
            raw_bytes,
            &svc.runtime,
            Some(entrypoint),
        )?;

        let port = self.allocate_port()?;
        let log_file = self
            .cfg
            .logs_dir
            .join(format!("{}_v{}_pod-{}.log", svc.slug, version, pod_index));

        let (cmd, build_log) = match self
            .build_and_prepare_pod_command(&svc.runtime, &pod_dir, entrypoint, port)
            .await
        {
            Ok(res) => res,
            Err(e) => {
                self.release_port(port);
                return Err(e);
            }
        };

        let t0 = Instant::now();
        let pid = match self
            .spawn_and_wait_pod_ready(
                &cmd,
                &pod_dir,
                &pod_tmp_dir,
                &log_file,
                port,
                &svc.health_path,
                &svc.slug,
                &pod_name,
                pod_index,
                total_replicas,
                version,
            )
            .await
        {
            Ok(p) => p,
            Err(e) => {
                self.release_port(port);
                return Err(e);
            }
        };
        let latency_ms = (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;

        sqlx::query(
            r#"
            INSERT INTO pods (
                id, service_id, deployment_id, version, pod_index, pod_name,
                pod_dir, log_file, port, pid, status, is_healthy, last_latency_ms, last_checked_at
            ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, 'RUNNING', TRUE, $11, NOW())
            "#,
        )
        .bind(&pod_id)
        .bind(&svc.id)
        .bind(deployment_id)
        .bind(version)
        .bind(pod_index)
        .bind(&pod_name)
        .bind(pod_dir.to_string_lossy().to_string())
        .bind(log_file.to_string_lossy().to_string())
        .bind(port as i32)
        .bind(pid as i64)
        .bind(latency_ms)
        .execute(&self.pool)
        .await?;

        let pod_row: PodRow = sqlx::query_as("SELECT * FROM pods WHERE id = $1")
            .bind(&pod_id)
            .fetch_one(&self.pool)
            .await?;

        let endpoint = Arc::new(PodEndpoint::new(
            pod_id,
            pod_name,
            pod_index,
            port,
            version,
        ));

        Ok((pod_row, endpoint, build_log))
    }

    fn prepare_pod_workspace(
        pod_dir: &Path,
        filename: &str,
        raw_bytes: &[u8],
        runtime: &str,
        explicit_entrypoint: Option<&str>,
    ) -> Result<String> {
        std::fs::create_dir_all(pod_dir)?;
        let safe_name = Path::new(filename)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "source".to_string());

        if safe_name.to_lowercase().ends_with(".zip") {
            let reader = Cursor::new(raw_bytes);
            let mut archive = ZipArchive::new(reader)?;
            for i in 0..archive.len() {
                let mut file = archive.by_index(i)?;
                let rel_raw = match file.enclosed_name() {
                    Some(p) => p.to_string_lossy().replace('\\', "/"),
                    None => anyhow::bail!("Zip Slip 보안 위반 경로 감지"),
                };
                let mut rel_clean = std::path::PathBuf::new();
                for comp in rel_raw.split('/').filter(|s| !s.is_empty() && *s != ".") {
                    if comp == ".." {
                        anyhow::bail!("Zip Slip 보안 위반 경로 감지");
                    }
                    rel_clean.push(comp);
                }
                if rel_clean.as_os_str().is_empty() {
                    continue;
                }
                let outpath = pod_dir.join(&rel_clean);
                if file.is_dir() || file.name().ends_with('/') || file.name().ends_with('\\') {
                    std::fs::create_dir_all(&outpath)?;
                } else {
                    if let Some(parent) = outpath.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    let mut outfile = std::fs::File::create(&outpath)?;
                    std::io::copy(&mut file, &mut outfile)?;
                }
            }
            if let Some(ep) = explicit_entrypoint {
                if pod_dir.join(ep).exists() {
                    return Ok(ep.to_string());
                }
            }
            Self::auto_detect_entrypoint(pod_dir, runtime)
        } else {
            let target = pod_dir.join(&safe_name);
            let mut f = std::fs::File::create(&target)?;
            f.write_all(raw_bytes)?;
            Ok(explicit_entrypoint.unwrap_or(&safe_name).to_string())
        }
    }

    fn auto_detect_entrypoint(pod_dir: &Path, runtime: &str) -> Result<String> {
        let candidates: &[&str] = match runtime {
            "python" => &["main.py", "app.py", "server.py", "api.py"],
            "nodejs" => &["index.js", "server.js", "app.js", "main.js", "index.mjs"],
            "java" => &["Main.java", "App.java", "Server.java", "ApiServer.java"],
            _ => &[],
        };
        for c in candidates {
            if pod_dir.join(c).exists() {
                return Ok((*c).to_string());
            }
        }
        let ext = match runtime {
            "python" => ".py",
            "nodejs" => ".js",
            "java" => ".java",
            _ => "",
        };
        for entry in WalkDir::new(pod_dir).into_iter().filter_map(|e| e.ok()) {
            let p = entry.path();
            if p.is_file() {
                let s = p.to_string_lossy();
                if s.contains("node_modules") || s.contains(".venv") {
                    continue;
                }
                if runtime == "java" && s.to_lowercase().ends_with(".jar") {
                    return Ok(p.strip_prefix(pod_dir)?.to_string_lossy().replace('\\', "/"));
                }
                if s.to_lowercase().ends_with(ext) {
                    return Ok(p.strip_prefix(pod_dir)?.to_string_lossy().replace('\\', "/"));
                }
            }
        }
        anyhow::bail!("{} 런타임 엔트리포인트 파일을 찾을 수 없습니다.", runtime)
    }

    async fn build_and_prepare_pod_command(
        &self,
        runtime: &str,
        pod_dir: &Path,
        entrypoint: &str,
        port: u16,
    ) -> Result<(Vec<String>, String)> {
        let mut logs = Vec::new();
        let entry_path = pod_dir.join(entrypoint);
        if !entry_path.exists() {
            anyhow::bail!("엔트리포인트 파일이 존재하지 않습니다: {}", entrypoint);
        }

        let (_, node_hook, java_agent) = ensure_hooks_ready(&self.cfg.hooks_dir);

        match runtime {
            "python" => {
                // Prefer workspace backend/.venv python if available (has FastAPI/uvicorn preinstalled)
                let venv_py = self
                    .cfg
                    .base_dir
                    .join("backend")
                    .join(".venv")
                    .join(if cfg!(windows) { "Scripts\\python.exe" } else { "bin/python" });
                let mut python_exe = if venv_py.exists() {
                    venv_py.to_string_lossy().to_string()
                } else {
                    "python".to_string()
                };

                let req_txt = pod_dir.join("requirements.txt");
                if req_txt.exists() {
                    let dir_clone = pod_dir.to_path_buf();
                    let out = tokio::task::spawn_blocking(move || {
                        let _ = Command::new("uv").args(["venv", ".venv"]).current_dir(&dir_clone).output();
                        let py = dir_clone.join(".venv").join(if cfg!(windows) { "Scripts\\python.exe" } else { "bin/python" });
                        let r = Command::new("uv")
                            .args(["pip", "install", "--python", &py.to_string_lossy(), "-r", "requirements.txt"])
                            .current_dir(&dir_clone)
                            .output();
                        (py, r)
                    })
                    .await?;
                    match out.1 {
                        Ok(res) if res.status.success() => {
                            python_exe = out.0.to_string_lossy().to_string();
                            logs.push("Pod 전용 uv 가상환경 패키지 설치 완료".to_string());
                        }
                        Ok(res) => {
                            anyhow::bail!(
                                "uv pip install 실패: {}",
                                String::from_utf8_lossy(&res.stderr)
                            );
                        }
                        Err(e) => {
                            anyhow::bail!("uv 실행 실패: {}", e);
                        }
                    }
                }

                let code_text = std::fs::read_to_string(&entry_path).unwrap_or_default();
                let re_fastapi = Regex::new(r"(?m)^([A-Za-z_][A-Za-z0-9_]*)\s*=\s*FastAPI\s*\(").unwrap();
                let has_runner = code_text.contains("uvicorn.run")
                    || code_text.contains("HTTPServer")
                    || code_text.contains("app.run(");

                let cmd = if let Some(caps) = re_fastapi.captures(&code_text) {
                    if !has_runner {
                        let app_var = &caps[1];
                        let mod_path = entrypoint.trim_end_matches(".py").replace(['/', '\\'], ".");
                        logs.push(format!("Pod FastAPI ASGI 앱 실행 ({}:{}) -> Port {}", mod_path, app_var, port));
                        vec![
                            python_exe,
                            "-m".to_string(),
                            "uvicorn".to_string(),
                            format!("{}:{}", mod_path, app_var),
                            "--host".to_string(),
                            "127.0.0.1".to_string(),
                            "--port".to_string(),
                            port.to_string(),
                        ]
                    } else {
                        logs.push(format!("Pod Python 스크립트 실행 ({}) -> Port {}", entrypoint, port));
                        vec![python_exe, "-u".to_string(), entrypoint.to_string()]
                    }
                } else {
                    logs.push(format!("Pod Python 스크립트 실행 ({}) -> Port {}", entrypoint, port));
                    vec![python_exe, "-u".to_string(), entrypoint.to_string()]
                };
                Ok((cmd, logs.join("\n")))
            }
            "nodejs" => {
                let pkg_json = pod_dir.join("package.json");
                if pkg_json.exists() && !pod_dir.join("node_modules").exists() {
                    let dir_clone = pod_dir.to_path_buf();
                    let npm_out = tokio::task::spawn_blocking(move || {
                        let npm_cmd = if cfg!(windows) { "npm.cmd" } else { "npm" };
                        Command::new(npm_cmd)
                            .args(["install", "--omit=dev", "--no-audit", "--no-fund"])
                            .current_dir(&dir_clone)
                            .output()
                    })
                    .await??;
                    if !npm_out.status.success() {
                        anyhow::bail!("npm install 실패: {}", String::from_utf8_lossy(&npm_out.stderr));
                    }
                    logs.push("Pod 전용 npm 의존성 설치 완료".to_string());
                }
                logs.push(format!("Pod Node.js + 포트 가상화 훅 실행 ({}) -> Port {}", entrypoint, port));
                Ok((
                    vec![
                        "node".to_string(),
                        "--require".to_string(),
                        node_hook.to_string_lossy().to_string(),
                        entrypoint.to_string(),
                    ],
                    logs.join("\n"),
                ))
            }
            "java" => {
                let mut cmd = vec!["java".to_string()];
                if let Some(agent) = java_agent {
                    cmd.push("-Xshare:off".to_string());
                    cmd.push(format!("-javaagent:{}", agent.to_string_lossy()));
                    logs.push("Java 포트 가상화 에이전트 적용됨".to_string());
                }
                cmd.push("-Dfile.encoding=UTF-8".to_string());

                if entrypoint.to_lowercase().ends_with(".jar") {
                    cmd.push("-jar".to_string());
                    cmd.push(entrypoint.to_string());
                    cmd.push(format!("--server.port={}", port));
                    logs.push(format!("Pod Executable JAR 실행 ({}) -> Port {}", entrypoint, port));
                    return Ok((cmd, logs.join("\n")));
                }

                let dir_clone = pod_dir.to_path_buf();
                let compile_res = tokio::task::spawn_blocking(move || {
                    let classes_dir = dir_clone.join("classes");
                    let _ = std::fs::create_dir_all(&classes_dir);
                    let mut sources = Vec::new();
                    for e in WalkDir::new(&dir_clone).into_iter().filter_map(|x| x.ok()) {
                        let p = e.path();
                        if p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("java") {
                            if let Ok(rel) = p.strip_prefix(&dir_clone) {
                                sources.push(rel.to_string_lossy().to_string());
                            }
                        }
                    }
                    let mut args = vec!["-encoding".to_string(), "UTF-8".to_string(), "-d".to_string(), "classes".to_string()];
                    args.extend(sources);
                    Command::new("javac").args(&args).current_dir(&dir_clone).output()
                })
                .await??;

                if !compile_res.status.success() {
                    anyhow::bail!(
                        "Java 컴파일 오류: {}",
                        String::from_utf8_lossy(&compile_res.stderr)
                    );
                }

                let src_text = std::fs::read_to_string(&entry_path).unwrap_or_default();
                let pkg_re = Regex::new(r"(?m)^\s*package\s+([A-Za-z0-9_.]+)\s*;").unwrap();
                let stem = entry_path
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "Main".to_string());
                let fqcn = if let Some(c) = pkg_re.captures(&src_text) {
                    format!("{}.{}", &c[1], stem)
                } else {
                    stem
                };

                cmd.extend(["-cp".to_string(), "classes".to_string(), fqcn.clone()]);
                logs.push(format!("Pod Java 컴파일 및 실행 ({}) -> Port {}", fqcn, port));
                Ok((cmd, logs.join("\n")))
            }
            _ => anyhow::bail!("지원하지 않는 런타임입니다: {}", runtime),
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn spawn_and_wait_pod_ready(
        &self,
        cmd: &[String],
        pod_dir: &Path,
        pod_tmp_dir: &Path,
        log_file: &Path,
        port: u16,
        health_path: &str,
        slug: &str,
        pod_name: &str,
        pod_index: i32,
        total_replicas: i32,
        version: i32,
    ) -> Result<u32> {
        if let Some(parent) = log_file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut lf = OpenOptions::new().create(true).append(true).open(log_file)?;
        writeln!(
            lf,
            "\n=== [{}] Starting Pod {} (v{}) on 127.0.0.1:{} ===",
            Utc::now().to_rfc3339(),
            pod_name,
            version,
            port
        )?;
        let out_file = lf.try_clone()?;
        let err_file = lf;

        let (py_hook_dir, _, _) = ensure_hooks_ready(&self.cfg.hooks_dir);
        let existing_pp = std::env::var("PYTHONPATH").unwrap_or_default();
        let py_path = if existing_pp.is_empty() {
            py_hook_dir.to_string_lossy().to_string()
        } else {
            format!("{}{}{}", py_hook_dir.to_string_lossy(), if cfg!(windows) { ";" } else { ":" }, existing_pp)
        };

        let mut command = Command::new(&cmd[0]);
        command
            .args(&cmd[1..])
            .current_dir(pod_dir)
            .stdout(Stdio::from(out_file))
            .stderr(Stdio::from(err_file))
            .env("PORT", port.to_string())
            .env("SERVER_PORT", port.to_string())
            .env("POLYSERVE_FORCE_PORT", port.to_string())
            .env("HOST", "127.0.0.1")
            .env("SERVICE_SLUG", slug)
            .env("SERVICE_VERSION", version.to_string())
            .env("POD_NAME", pod_name)
            .env("POD_INDEX", pod_index.to_string())
            .env("POD_REPLICAS", total_replicas.to_string())
            .env("POD_DIR", pod_dir.to_string_lossy().to_string())
            .env("TMP", pod_tmp_dir.to_string_lossy().to_string())
            .env("TEMP", pod_tmp_dir.to_string_lossy().to_string())
            .env("PYTHONPATH", py_path)
            .env("PYTHONUNBUFFERED", "1")
            .env("PYTHONIOENCODING", "utf-8");

        let mut child = command.spawn().with_context(|| format!("Failed spawning {:?}", cmd))?;
        let pid = child.id();

        let norm_health = if health_path.starts_with('/') {
            health_path.to_string()
        } else {
            format!("/{}", health_path)
        };
        let probe_url = format!("http://127.0.0.1:{}{}", port, norm_health);
        let deadline = Instant::now() + Duration::from_secs_f64(self.cfg.startup_timeout_sec);

        while Instant::now() < deadline {
            if let Ok(Some(status)) = child.try_wait() {
                let tail = Self::read_log_tail(log_file, 2500);
                anyhow::bail!("Pod 프로세스 조기 종료 (exit={}):\n{}", status, tail);
            }
            if let Ok(resp) = self.http_client.get(&probe_url).timeout(Duration::from_millis(1200)).send().await {
                if resp.status().as_u16() < 500 {
                    // Reap child process in background thread when it exits so it never becomes a <defunct> zombie
                    std::thread::spawn(move || {
                        let _ = child.wait();
                    });
                    return Ok(pid);
                }
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }

        let _ = child.kill();
        let _ = child.wait();
        let tail = Self::read_log_tail(log_file, 2500);
        anyhow::bail!("Pod {} 응답 타임아웃 ({}):\n{}", pod_name, probe_url, tail)
    }

    pub fn read_log_tail(path: &Path, max_chars: usize) -> String {
        let Ok(content) = std::fs::read_to_string(path) else {
            return String::new();
        };
        if content.len() > max_chars {
            let start = content.char_indices().rev().nth(max_chars).map(|(i, _)| i).unwrap_or(0);
            content[start..].to_string()
        } else {
            content
        }
    }

    pub async fn start_service(&self, service_id_or_slug: &str) -> Result<ServiceResponse> {
        let svc = self.find_service(service_id_or_slug).await?;
        self.start_service_internal(&svc.id).await?;
        self.get_service_response(&svc.id).await
    }

    async fn start_service_internal(&self, service_id: &str) -> Result<()> {
        let lock = self.get_lock(service_id);
        let _guard = lock.lock().await;

        let svc: ServiceRow = sqlx::query_as("SELECT * FROM services WHERE id = $1")
            .bind(service_id)
            .fetch_one(&self.pool)
            .await?;

        let existing_pods: Vec<PodRow> = sqlx::query_as(
            "SELECT * FROM pods WHERE service_id = $1 AND status = 'RUNNING'",
        )
        .bind(&svc.id)
        .fetch_all(&self.pool)
        .await?;

        if svc.status == "RUNNING" && !existing_pods.is_empty() {
            return Ok(());
        }

        let dep_id = svc.active_deployment_id.clone().context("시작할 배포 버전이 없습니다.")?;
        let (filename, entrypoint, raw_bytes, version) = self.load_deployment_artifact(&dep_id).await?;
        let replicas = svc.replicas.clamp(1, 16);
        let mut endpoints = Vec::new();

        for idx in 0..replicas {
            let (pod_row, ep, _) = self
                .spawn_single_pod(&svc, &dep_id, version, idx, replicas, &filename, &raw_bytes, &entrypoint)
                .await?;
            let _ = pod_row;
            endpoints.push(ep);
        }

        let pool_handle = self.lb.get_or_create(&svc.id, &svc.slug, &svc.lb_strategy);
        pool_handle.replace_pods(endpoints);

        sqlx::query(
            "UPDATE services SET status = 'RUNNING', is_healthy = TRUE, last_error = NULL, started_at = NOW(), updated_at = NOW() WHERE id = $1",
        )
        .bind(&svc.id)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    pub async fn stop_service(&self, service_id_or_slug: &str) -> Result<ServiceResponse> {
        let svc = self.find_service(service_id_or_slug).await?;
        let lock = self.get_lock(&svc.id);
        let _guard = lock.lock().await;

        self.lb.remove(&svc.slug);

        let running_pods: Vec<PodRow> = sqlx::query_as(
            "SELECT * FROM pods WHERE service_id = $1 AND status = 'RUNNING'",
        )
        .bind(&svc.id)
        .fetch_all(&self.pool)
        .await?;

        for p in running_pods {
            if let Some(pid) = p.pid {
                Self::terminate_pid_tree(pid as u32);
            }
            self.release_port(p.port as u16);
            sqlx::query("UPDATE pods SET status = 'STOPPED', is_healthy = FALSE, pid = NULL, stopped_at = NOW() WHERE id = $1")
                .bind(&p.id)
                .execute(&self.pool)
                .await?;
        }

        sqlx::query(
            "UPDATE services SET status = 'STOPPED', is_healthy = FALSE, cpu_percent = 0.0, memory_mb = 0.0, started_at = NULL, updated_at = NOW() WHERE id = $1",
        )
        .bind(&svc.id)
        .execute(&self.pool)
        .await?;

        self.get_service_response(&svc.id).await
    }

    pub async fn restart_service(&self, service_id_or_slug: &str) -> Result<ServiceResponse> {
        let svc = self.find_service(service_id_or_slug).await?;
        if svc.status != "RUNNING" {
            return self.start_service(&svc.id).await;
        }
        // Zero-downtime rolling restart by re-deploying current active artifact
        let dep_id = svc.active_deployment_id.clone().context("활성 배포가 없습니다.")?;
        let (filename, entrypoint, raw_bytes, _) = self.load_deployment_artifact(&dep_id).await?;

        self.deploy_version(&svc.id, &filename, raw_bytes, Some(&entrypoint), true)
            .await?;
        self.get_service_response(&svc.id).await
    }

    pub async fn scale_service(&self, service_id_or_slug: &str, target_replicas: i32) -> Result<ServiceResponse> {
        let target_replicas = target_replicas.clamp(1, 16);
        let svc = self.find_service(service_id_or_slug).await?;
        let lock = self.get_lock(&svc.id);
        let _guard = lock.lock().await;

        sqlx::query("UPDATE services SET replicas = $1, updated_at = NOW() WHERE id = $2")
            .bind(target_replicas)
            .bind(&svc.id)
            .execute(&self.pool)
            .await?;

        if svc.status != "RUNNING" {
            return self.get_service_response(&svc.id).await;
        }

        let current_pods: Vec<PodRow> = sqlx::query_as(
            "SELECT * FROM pods WHERE service_id = $1 AND status = 'RUNNING' ORDER BY pod_index ASC",
        )
        .bind(&svc.id)
        .fetch_all(&self.pool)
        .await?;

        let current_count = current_pods.len() as i32;
        let pool_handle = self.lb.get_or_create(&svc.id, &svc.slug, &svc.lb_strategy);

        if target_replicas > current_count {
            let dep_id = svc.active_deployment_id.clone().context("활성 배포 없음")?;
            let (filename, entrypoint, raw_bytes, version) = self.load_deployment_artifact(&dep_id).await?;

            let max_idx = current_pods.iter().map(|p| p.pod_index).max().unwrap_or(-1);
            for offset in 1..=(target_replicas - current_count) {
                let idx = max_idx + offset;
                let (_, ep, _) = self
                    .spawn_single_pod(&svc, &dep_id, version, idx, target_replicas, &filename, &raw_bytes, &entrypoint)
                    .await?;
                pool_handle.add_pod(ep);
            }
            info!("Scaled UP '{}' from {} -> {} pods", svc.slug, current_count, target_replicas);
        } else if target_replicas < current_count {
            let excess = (current_count - target_replicas) as usize;
            let to_remove: Vec<PodRow> = current_pods.into_iter().rev().take(excess).collect();
            for p in &to_remove {
                pool_handle.remove_pod_by_id(&p.id);
                let _ = sqlx::query("UPDATE pods SET status = 'DRAINING', is_healthy = FALSE WHERE id = $1")
                    .bind(&p.id)
                    .execute(&self.pool)
                    .await;
            }
            // Gracefully drain and terminate removed pods
            self.drain_and_retire_pods(to_remove, "STOPPED");
            info!("Scaled DOWN '{}' from {} -> {} pods", svc.slug, current_count, target_replicas);
        }

        self.get_service_response(&svc.id).await
    }

    async fn load_deployment_artifact(&self, dep_id: &str) -> Result<(String, String, Vec<u8>, i32)> {
        let row: (String, String, Vec<u8>, i32) = sqlx::query_as(
            "SELECT filename, entrypoint, COALESCE(artifact_bytes, '\\x'::bytea), version FROM deployments WHERE id = $1",
        )
        .bind(dep_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(row)
    }

    fn drain_and_retire_pods(&self, pods: Vec<PodRow>, final_status: &'static str) {
        if pods.is_empty() {
            return;
        }
        let pool_db = self.pool.clone();
        let reserved = self.reserved_ports.clone();
        let grace = self.cfg.drain_grace_ms;
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(grace)).await;
            for p in pods {
                if let Some(pid) = p.pid {
                    Self::terminate_pid_tree(pid as u32);
                }
                reserved.remove(&(p.port as u16));
                let _ = sqlx::query(
                    "UPDATE pods SET status = $1, stopped_at = NOW(), pid = NULL WHERE id = $2",
                )
                .bind(final_status)
                .bind(&p.id)
                .execute(&pool_db)
                .await;
            }
        });
    }

    pub async fn delete_service(&self, service_id_or_slug: &str) -> Result<String> {
        let svc = self.stop_service(service_id_or_slug).await?;
        self.rl.remove_service(&svc.id);
        sqlx::query("DELETE FROM services WHERE id = $1")
            .bind(&svc.id)
            .execute(&self.pool)
            .await?;
        let dir = self.cfg.pods_dir.join(&svc.id);
        let _ = std::fs::remove_dir_all(dir);
        Ok(svc.slug)
    }

    pub async fn find_service(&self, id_or_slug: &str) -> Result<ServiceRow> {
        let svc: Option<ServiceRow> = sqlx::query_as(
            "SELECT * FROM services WHERE id = $1 OR slug = $1 LIMIT 1",
        )
        .bind(id_or_slug)
        .fetch_optional(&self.pool)
        .await?;
        svc.with_context(|| format!("서비스를 찾을 수 없습니다: {}", id_or_slug))
    }

    pub async fn get_service_response(&self, service_id: &str) -> Result<ServiceResponse> {
        let svc: ServiceRow = sqlx::query_as("SELECT * FROM services WHERE id = $1")
            .bind(service_id)
            .fetch_one(&self.pool)
            .await?;
        let pods: Vec<PodRow> = sqlx::query_as(
            "SELECT * FROM pods WHERE service_id = $1 AND status = 'RUNNING' ORDER BY pod_index ASC",
        )
        .bind(&svc.id)
        .fetch_all(&self.pool)
        .await?;
        Ok(Self::build_service_response(svc, pods))
    }

    pub fn build_service_response(svc: ServiceRow, pods: Vec<PodRow>) -> ServiceResponse {
        let uptime_seconds = if svc.status == "RUNNING" {
            svc.started_at.map(|st| {
                ((Utc::now() - st).num_milliseconds().max(0) as f64 / 1000.0 * 10.0).round() / 10.0
            })
        } else {
            None
        };
        let running_pods = pods.len();
        let healthy_pods = pods.iter().filter(|p| p.is_healthy).count();
        let active_port = pods.first().map(|p| p.port);
        let active_pid = pods.first().and_then(|p| p.pid);
        let gateway_url = format!("/gateway/{}", svc.slug);

        ServiceResponse {
            id: svc.id,
            name: svc.name,
            slug: svc.slug,
            description: svc.description,
            runtime: svc.runtime,
            entrypoint: svc.entrypoint,
            health_path: svc.health_path,
            status: svc.status,
            active_version: svc.active_version,
            active_deployment_id: svc.active_deployment_id,
            replicas: svc.replicas,
            running_pods,
            healthy_pods,
            lb_strategy: svc.lb_strategy,
            rate_limit_enabled: svc.rate_limit_enabled,
            rate_limit_rps: svc.rate_limit_rps,
            rate_limit_burst: svc.rate_limit_burst,
            rate_limit_key: svc.rate_limit_key,
            active_port,
            active_pid,
            is_healthy: svc.is_healthy,
            last_latency_ms: svc.last_latency_ms,
            cpu_percent: svc.cpu_percent,
            memory_mb: svc.memory_mb,
            last_checked_at: svc.last_checked_at,
            last_error: svc.last_error,
            total_requests: svc.total_requests,
            rate_limited_requests: svc.rate_limited_requests,
            started_at: svc.started_at,
            created_at: svc.created_at,
            updated_at: svc.updated_at,
            gateway_url,
            uptime_seconds,
            pods,
        }
    }

    async fn respawn_dead_pod(
        &self,
        svc: &ServiceRow,
        pod: &PodRow,
        total_replicas: i32,
    ) -> Result<(u16, u32, f64)> {
        let current_status: Option<String> = sqlx::query_scalar("SELECT status FROM pods WHERE id = $1")
            .bind(&pod.id)
            .fetch_optional(&self.pool)
            .await?;
        if current_status.as_deref() != Some("RUNNING") {
            anyhow::bail!("Pod 상태가 RUNNING이 아니므로 재기동을 건너뜁니다");
        }

        self.release_port(pod.port as u16);
        let new_port = self.allocate_port()?;
        let pod_dir = std::path::PathBuf::from(&pod.pod_dir);
        let pod_tmp_dir = pod_dir.join(".tmp");
        let _ = std::fs::create_dir_all(&pod_tmp_dir);
        let log_file = std::path::PathBuf::from(&pod.log_file);

        let (cmd, _build_log) = match self
            .build_and_prepare_pod_command(&svc.runtime, &pod_dir, &svc.entrypoint, new_port)
            .await
        {
            Ok(res) => res,
            Err(e) => {
                self.release_port(new_port);
                return Err(e);
            }
        };

        let t0 = Instant::now();
        let new_pid = match self
            .spawn_and_wait_pod_ready(
                &cmd,
                &pod_dir,
                &pod_tmp_dir,
                &log_file,
                new_port,
                &svc.health_path,
                &svc.slug,
                &pod.pod_name,
                pod.pod_index,
                total_replicas,
                pod.version,
            )
            .await
        {
            Ok(p) => p,
            Err(e) => {
                self.release_port(new_port);
                return Err(e);
            }
        };
        let latency_ms = (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;

        let updated = sqlx::query(
            "UPDATE pods SET port = $1, pid = $2, is_healthy = TRUE, last_latency_ms = $3, last_checked_at = NOW(), last_error = NULL WHERE id = $4 AND status = 'RUNNING'",
        )
        .bind(new_port as i32)
        .bind(new_pid as i64)
        .bind(latency_ms)
        .bind(&pod.id)
        .execute(&self.pool)
        .await?;

        if updated.rows_affected() == 0 {
            Self::terminate_pid_tree(new_pid);
            self.release_port(new_port);
            anyhow::bail!("Pod가 재기동 중 중지되어 새 프로세스를 정리했습니다");
        }

        Ok((new_port, new_pid, latency_ms))
    }

    pub async fn run_health_check_cycle(&self) {
        let running_services: Vec<ServiceRow> = match sqlx::query_as(
            "SELECT * FROM services WHERE status = 'RUNNING'",
        )
        .fetch_all(&self.pool)
        .await
        {
            Ok(v) => v,
            Err(_) => return,
        };

        if running_services.is_empty() {
            return;
        }

        let mut sys = System::new();
        sys.refresh_processes_specifics(
            sysinfo::ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing().with_cpu().with_memory(),
        );

        let mut pid_children: HashMap<u32, Vec<u32>> = HashMap::new();
        for (pid, proc_info) in sys.processes() {
            if let Some(parent) = proc_info.parent() {
                pid_children.entry(parent.as_u32()).or_default().push(pid.as_u32());
            }
        }

        for svc in running_services {
            let pods: Vec<PodRow> = match sqlx::query_as(
                "SELECT * FROM pods WHERE service_id = $1 AND status = 'RUNNING' ORDER BY pod_index ASC",
            )
            .bind(&svc.id)
            .fetch_all(&self.pool)
            .await
            {
                Ok(v) => v,
                Err(_) => continue,
            };

            let pool_handle = self.lb.get_or_create(&svc.id, &svc.slug, &svc.lb_strategy);
            let mut svc_cpu = 0.0_f64;
            let mut svc_mem = 0.0_f64;
            let mut latencies = Vec::new();
            let mut healthy_count = 0usize;
            let mut last_err: Option<String> = None;

            for pod in &pods {
                let (alive, cpu, mem) = if let Some(pid_i64) = pod.pid {
                    let root_pid = pid_i64 as u32;
                    if let Some(root_proc) = sys.process(Pid::from_u32(root_pid)) {
                        if root_proc.status() != sysinfo::ProcessStatus::Zombie {
                        let mut queue = vec![root_pid];
                        let mut c_sum = 0.0_f64;
                        let mut m_sum = 0_u64;
                        while let Some(cur) = queue.pop() {
                            if let Some(p) = sys.process(Pid::from_u32(cur)) {
                                c_sum += p.cpu_usage() as f64;
                                m_sum += p.memory();
                            }
                            if let Some(children) = pid_children.get(&cur) {
                                queue.extend(children.iter().copied());
                            }
                        }
                        (true, (c_sum * 100.0).round() / 100.0, ((m_sum as f64 / (1024.0 * 1024.0)) * 100.0).round() / 100.0)
                        } else {
                            (false, 0.0, 0.0)
                        }
                    } else {
                        (false, 0.0, 0.0)
                    }
                } else {
                    (false, 0.0, 0.0)
                };

                if !alive {
                    pool_handle.set_pod_health(&pod.id, false);
                    tracing::warn!(
                        "Pod '{}' (pid={:?}) 비정상 종료 감지 -> 자동 재기동 시도",
                        pod.pod_name, pod.pid
                    );
                    match self.respawn_dead_pod(&svc, &pod, pods.len() as i32).await {
                        Ok((new_port, new_pid, lat)) => {
                            pool_handle.replace_pod_endpoint(Arc::new(PodEndpoint::new(
                                pod.id.clone(),
                                pod.pod_name.clone(),
                                pod.pod_index,
                                new_port,
                                pod.version,
                            )));
                            healthy_count += 1;
                            latencies.push(lat);
                            info!(
                                "Pod '{}' 자동 재기동 성공 (port={}, pid={}, latency={}ms)",
                                pod.pod_name, new_port, new_pid, lat
                            );
                        }
                        Err(e) => {
                            let err_msg = format!("Pod 프로세스 비정상 종료 및 자동 재기동 실패: {}", e);
                            last_err = Some(err_msg.clone());
                            let _ = sqlx::query(
                                "UPDATE pods SET is_healthy = FALSE, cpu_percent = 0, memory_mb = 0, last_checked_at = NOW(), last_error = $1 WHERE id = $2",
                            )
                            .bind(&err_msg)
                            .bind(&pod.id)
                            .execute(&self.pool)
                            .await;
                        }
                    }
                    continue;
                }

                let norm_health = if svc.health_path.starts_with('/') {
                    svc.health_path.clone()
                } else {
                    format!("/{}", svc.health_path)
                };
                let url = format!("http://127.0.0.1:{}{}", pod.port, norm_health);
                let t0 = Instant::now();
                let (pod_healthy, code_opt, lat_opt, pod_err) = match self
                    .http_client
                    .get(&url)
                    .timeout(Duration::from_millis(2500))
                    .send()
                    .await
                {
                    Ok(resp) => {
                        let lat = (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
                        let st = resp.status().as_u16() as i32;
                        let ok = st < 500;
                        if ok {
                            (true, Some(st), Some(lat), None)
                        } else {
                            (false, Some(st), Some(lat), Some(format!("HTTP {}", st)))
                        }
                    }
                    Err(e) => {
                        let lat = (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
                        (false, None, Some(lat), Some(e.to_string()))
                    }
                };

                pool_handle.set_pod_health(&pod.id, pod_healthy);
                if pod_healthy {
                    healthy_count += 1;
                } else if pod_err.is_some() {
                    last_err = pod_err.clone();
                }
                if let Some(l) = lat_opt {
                    latencies.push(l);
                }
                svc_cpu += cpu;
                svc_mem += mem;

                let _ = sqlx::query(
                    "UPDATE pods SET is_healthy = $1, last_latency_ms = $2, cpu_percent = $3, memory_mb = $4, last_checked_at = NOW(), last_error = $5 WHERE id = $6",
                )
                .bind(pod_healthy)
                .bind(lat_opt)
                .bind(cpu)
                .bind(mem)
                .bind(&pod_err)
                .bind(&pod.id)
                .execute(&self.pool)
                .await;

                let _ = sqlx::query(
                    "INSERT INTO health_logs (service_id, pod_name, is_healthy, status_code, latency_ms, cpu_percent, memory_mb, error_message) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
                )
                .bind(&svc.id)
                .bind(&pod.pod_name)
                .bind(pod_healthy)
                .bind(code_opt)
                .bind(lat_opt)
                .bind(cpu)
                .bind(mem)
                .bind(&pod_err)
                .execute(&self.pool)
                .await;
            }

            let svc_healthy = healthy_count > 0;
            let avg_lat = if latencies.is_empty() {
                None
            } else {
                Some(((latencies.iter().sum::<f64>() / latencies.len() as f64) * 100.0).round() / 100.0)
            };

            let _ = sqlx::query(
                "UPDATE services SET is_healthy = $1, last_latency_ms = $2, cpu_percent = $3, memory_mb = $4, last_checked_at = NOW(), last_error = $5 WHERE id = $6",
            )
            .bind(svc_healthy)
            .bind(avg_lat)
            .bind((svc_cpu * 100.0).round() / 100.0)
            .bind((svc_mem * 100.0).round() / 100.0)
            .bind(if svc_healthy { None } else { last_err })
            .bind(&svc.id)
            .execute(&self.pool)
            .await;

            // Keep recent 100 health logs per service
            let _ = sqlx::query(
                "DELETE FROM health_logs WHERE service_id = $1 AND id NOT IN (SELECT id FROM health_logs WHERE service_id = $1 ORDER BY checked_at DESC LIMIT 100)",
            )
            .bind(&svc.id)
            .execute(&self.pool)
            .await;
        }
    }
}
