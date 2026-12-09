use anyhow::{Context, Result};
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use std::path::{Path, PathBuf};
use std::process::Command;
use tracing::{info, warn};

use crate::config::Config;

pub struct DatabaseHandle {
    pub pool: PgPool,
    pub mode: String,
    pub uri_masked: String,
    pub pgdata_dir: Option<PathBuf>,
    pub pg_bin_dir: Option<PathBuf>,
}

impl DatabaseHandle {
    pub fn shutdown_embedded(&self) {
        if let (Some(pgdata), Some(bin_dir)) = (&self.pgdata_dir, &self.pg_bin_dir) {
            let pg_ctl = bin_dir.join(if cfg!(windows) { "pg_ctl.exe" } else { "pg_ctl" });
            if pg_ctl.exists() && pgdata.join("postmaster.pid").exists() {
                info!("Stopping backend2 embedded PostgreSQL 16...");
                let _ = Command::new(pg_ctl)
                    .args(["-D", &pgdata.to_string_lossy(), "stop", "-m", "fast"])
                    .output();
            }
        }
    }
}

fn find_pg_bin_dir(base_dir: &Path) -> Option<PathBuf> {
    let candidates = [
        base_dir
            .join("backend")
            .join(".venv")
            .join("Lib")
            .join("site-packages")
            .join("pgserver")
            .join("pginstall")
            .join("bin"),
        PathBuf::from(r"C:\Program Files\PostgreSQL\16\bin"),
        PathBuf::from(r"C:\Program Files\PostgreSQL\17\bin"),
    ];
    for c in candidates {
        let ctl = c.join(if cfg!(windows) { "pg_ctl.exe" } else { "pg_ctl" });
        if ctl.exists() {
            return Some(c);
        }
    }
    None
}

fn start_embedded_postgres(cfg: &Config) -> Result<(String, PathBuf)> {
    let bin_dir = find_pg_bin_dir(&cfg.base_dir)
        .context("PostgreSQL binary (pg_ctl) not found. Set DATABASE_URL or install backend venv pgserver.")?;

    let initdb = bin_dir.join(if cfg!(windows) { "initdb.exe" } else { "initdb" });
    let pg_ctl = bin_dir.join(if cfg!(windows) { "pg_ctl.exe" } else { "pg_ctl" });
    let pgdata = &cfg.pgdata_dir;

    if !pgdata.join("PG_VERSION").exists() {
        std::fs::create_dir_all(pgdata)?;
        info!("Initializing embedded PostgreSQL 16 cluster at {:?}...", pgdata);
        let out = Command::new(&initdb)
            .args([
                "-D",
                &pgdata.to_string_lossy(),
                "-U",
                "postgres",
                "-A",
                "trust",
                "-E",
                "UTF8",
                "--no-locale",
            ])
            .output()
            .context("Failed to execute initdb")?;
        if !out.status.success() {
            anyhow::bail!(
                "initdb failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }

    // Stop stale instance if postmaster.pid exists from an ungraceful exit
    if pgdata.join("postmaster.pid").exists() {
        let _ = Command::new(&pg_ctl)
            .args(["-D", &pgdata.to_string_lossy(), "stop", "-m", "immediate"])
            .output();
    }

    let pg_log = cfg.data_dir.join("postgresql2.log");
    let port_arg = format!("-p {}", cfg.embedded_pg_port);
    info!(
        "Starting embedded PostgreSQL 16 for backend2 on 127.0.0.1:{}...",
        cfg.embedded_pg_port
    );

    let status = Command::new(&pg_ctl)
        .args([
            "-D",
            &pgdata.to_string_lossy(),
            "-w",
            "-o",
            "-h 127.0.0.1",
            "-o",
            &port_arg,
            "-l",
            &pg_log.to_string_lossy(),
            "start",
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .context("Failed to execute pg_ctl start")?;

    if !status.success() {
        warn!("pg_ctl start exited with status: {}", status);
    }

    let uri = format!(
        "postgresql://postgres@127.0.0.1:{}/postgres",
        cfg.embedded_pg_port
    );
    Ok((uri, bin_dir))
}

pub async fn init_database(cfg: &Config) -> Result<DatabaseHandle> {
    let (uri, mode, pgdata_dir, pg_bin_dir) = if let Some(ext) = &cfg.database_url {
        (
            ext.replace("postgresql+psycopg://", "postgresql://"),
            "external_postgresql".to_string(),
            None,
            None,
        )
    } else {
        let (uri, bin_dir) = start_embedded_postgres(cfg)?;
        (
            uri,
            "embedded_pg16".to_string(),
            Some(cfg.pgdata_dir.clone()),
            Some(bin_dir),
        )
    };

    let pool = PgPoolOptions::new()
        .max_connections(25)
        .connect(&uri)
        .await
        .context("Failed to connect to PostgreSQL registry")?;

    run_migrations(&pool).await?;

    let uri_masked = uri.split('@').last().unwrap_or(&uri).to_string();
    info!("PostgreSQL Registry connected ({}): {}", mode, uri_masked);

    Ok(DatabaseHandle {
        pool,
        mode,
        uri_masked,
        pgdata_dir,
        pg_bin_dir,
    })
}

async fn run_migrations(pool: &PgPool) -> Result<()> {
    let stmts = [
        r#"
        CREATE TABLE IF NOT EXISTS services (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            slug TEXT NOT NULL UNIQUE,
            description TEXT NOT NULL DEFAULT '',
            runtime TEXT NOT NULL,
            entrypoint TEXT NOT NULL,
            health_path TEXT NOT NULL DEFAULT '/',
            status TEXT NOT NULL DEFAULT 'STOPPED',
            active_version INTEGER NOT NULL DEFAULT 0,
            active_deployment_id TEXT,
            replicas INTEGER NOT NULL DEFAULT 1,
            lb_strategy TEXT NOT NULL DEFAULT 'round_robin',
            rate_limit_enabled BOOLEAN NOT NULL DEFAULT FALSE,
            rate_limit_rps DOUBLE PRECISION NOT NULL DEFAULT 10.0,
            rate_limit_burst INTEGER NOT NULL DEFAULT 20,
            rate_limit_key TEXT NOT NULL DEFAULT 'global',
            is_healthy BOOLEAN NOT NULL DEFAULT FALSE,
            last_latency_ms DOUBLE PRECISION,
            cpu_percent DOUBLE PRECISION NOT NULL DEFAULT 0.0,
            memory_mb DOUBLE PRECISION NOT NULL DEFAULT 0.0,
            last_checked_at TIMESTAMPTZ,
            last_error TEXT,
            total_requests BIGINT NOT NULL DEFAULT 0,
            rate_limited_requests BIGINT NOT NULL DEFAULT 0,
            started_at TIMESTAMPTZ,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        )
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS deployments (
            id TEXT PRIMARY KEY,
            service_id TEXT NOT NULL REFERENCES services(id) ON DELETE CASCADE,
            version INTEGER NOT NULL,
            filename TEXT NOT NULL,
            entrypoint TEXT NOT NULL,
            artifact_bytes BYTEA,
            status TEXT NOT NULL DEFAULT 'BUILDING',
            build_log TEXT NOT NULL DEFAULT '',
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            activated_at TIMESTAMPTZ,
            stopped_at TIMESTAMPTZ
        )
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS pods (
            id TEXT PRIMARY KEY,
            service_id TEXT NOT NULL REFERENCES services(id) ON DELETE CASCADE,
            deployment_id TEXT NOT NULL REFERENCES deployments(id) ON DELETE CASCADE,
            version INTEGER NOT NULL,
            pod_index INTEGER NOT NULL,
            pod_name TEXT NOT NULL,
            pod_dir TEXT NOT NULL,
            log_file TEXT NOT NULL,
            port INTEGER NOT NULL,
            pid BIGINT,
            status TEXT NOT NULL DEFAULT 'STARTING',
            is_healthy BOOLEAN NOT NULL DEFAULT FALSE,
            last_latency_ms DOUBLE PRECISION,
            cpu_percent DOUBLE PRECISION NOT NULL DEFAULT 0.0,
            memory_mb DOUBLE PRECISION NOT NULL DEFAULT 0.0,
            total_requests BIGINT NOT NULL DEFAULT 0,
            active_connections INTEGER NOT NULL DEFAULT 0,
            last_checked_at TIMESTAMPTZ,
            last_error TEXT,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            stopped_at TIMESTAMPTZ
        )
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS health_logs (
            id BIGSERIAL PRIMARY KEY,
            service_id TEXT NOT NULL REFERENCES services(id) ON DELETE CASCADE,
            pod_name TEXT NOT NULL DEFAULT 'aggregate',
            is_healthy BOOLEAN NOT NULL,
            status_code INTEGER,
            latency_ms DOUBLE PRECISION,
            cpu_percent DOUBLE PRECISION NOT NULL DEFAULT 0.0,
            memory_mb DOUBLE PRECISION NOT NULL DEFAULT 0.0,
            error_message TEXT,
            checked_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        )
        "#,
        r#"CREATE INDEX IF NOT EXISTS idx_pods_service_status ON pods(service_id, status)"#,
        r#"CREATE INDEX IF NOT EXISTS idx_health_logs_service ON health_logs(service_id, checked_at DESC)"#,
    ];

    for sql in stmts {
        sqlx::query(sql).execute(pool).await?;
    }
    Ok(())
}
