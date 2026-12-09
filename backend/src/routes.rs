use axum::{
    body::Body,
    extract::{ConnectInfo, DefaultBodyLimit, Multipart, Path, Query, Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode},
    response::{IntoResponse, Response},
    routing::{any, get, post, put},
    Json, Router,
};
use serde::Deserialize;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Instant;
use utoipa::OpenApi;
use utoipa_swagger_ui::SwaggerUi;

use crate::balancer::{LbStrategy, RateLimitRule};
use crate::models::{
    DeploymentRow, HealthLogRow, HealthOverviewResponse, PodLogItem, PodRow, PostgresStatusInfo,
    SampleTemplateItem, ScaleServiceRequest, ServiceDetailResponse, ServiceInvokeRequest,
    ServiceInvokeResponse, ServiceLogsResponse, ServiceResponse, ServiceRow, UpdateBalancerRequest,
    UpdateRateLimitRequest,
};
use crate::pod_manager::PodManager;
use crate::samples::get_samples;

pub struct AppState {
    pub pm: Arc<PodManager>,
    pub db_mode: String,
    pub db_uri_masked: String,
}

pub type SharedState = Arc<AppState>;

#[derive(Debug)]
pub struct ApiError(pub StatusCode, pub String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = serde_json::json!({ "detail": self.1 });
        (self.0, Json(body)).into_response()
    }
}

impl From<anyhow::Error> for ApiError {
    fn from(err: anyhow::Error) -> Self {
        let msg = err.to_string();
        if msg.contains("찾을 수 없습니다") {
            ApiError(StatusCode::NOT_FOUND, msg)
        } else {
            ApiError(StatusCode::INTERNAL_SERVER_ERROR, msg)
        }
    }
}

#[derive(OpenApi)]
#[openapi(
    info(
        title = "PolyServe Rust Backend — N-Pod Isolated API Portal, Load Balancer & Rate Limiter",
        version = "2.0.0",
        description = "Rust(Axum + Tokio + SQLx) 기반 멀티 런타임 API 포탈 v2\n\n- **N-Pod 격리 실행**: 각 서비스를 N개의 독립 Pod 작업공간/포트/프로세스로 격리 실행 및 실시간 스케일링\n- **내장 로드밸런서**: Round-Robin, Least-Connections, Random, IP-Hash 부하 분산 및 비정상 Pod 자동 격리\n- **API별 Rate Limiting**: Token Bucket 기반 초당 요청 제한(`HTTP 429 Too Many Requests`)\n- **무중단 Blue-Green Pod 교체**: N개의 새 Pod가 헬스체크 통과 후 원자적으로 풀 교체"
    ),
    paths(
        list_services,
        get_service_detail,
        delete_service,
        start_service,
        stop_service,
        restart_service,
        scale_service,
        list_service_pods,
        update_balancer,
        update_rate_limit,
        get_health_overview,
        trigger_health_check_now,
        get_service_logs,
        list_samples,
        deploy_sample,
        invoke_service_structured
    ),
    components(schemas(
        ServiceRow,
        PodRow,
        DeploymentRow,
        HealthLogRow,
        ServiceResponse,
        ServiceDetailResponse,
        PostgresStatusInfo,
        HealthOverviewResponse,
        ScaleServiceRequest,
        UpdateBalancerRequest,
        UpdateRateLimitRequest,
        ServiceInvokeRequest,
        ServiceInvokeResponse,
        ServiceLogsResponse,
        PodLogItem,
        SampleTemplateItem
    ))
)]
pub struct ApiDoc;

pub fn build_api_router(state: SharedState) -> Router {
    let swagger = SwaggerUi::new("/docs").url("/openapi.json", ApiDoc::openapi());

    Router::new()
        .route("/api/services", get(list_services).post(create_service))
        .route(
            "/api/services/{id}",
            get(get_service_detail).delete(delete_service),
        )
        .route("/api/services/{id}/deploy", post(hot_swap_deploy))
        .route("/api/services/{id}/deployments", get(list_deployments))
        .route("/api/services/{id}/start", post(start_service))
        .route("/api/services/{id}/stop", post(stop_service))
        .route("/api/services/{id}/restart", post(restart_service))
        .route("/api/services/{id}/scale", post(scale_service))
        .route("/api/services/{id}/pods", get(list_service_pods))
        .route("/api/services/{id}/balancer", put(update_balancer))
        .route("/api/services/{id}/rate-limit", put(update_rate_limit))
        .route("/api/services/{id}/logs", get(get_service_logs))
        .route("/api/services/{id}/invoke", post(invoke_service_structured))
        .route("/api/health/overview", get(get_health_overview))
        .route("/api/health/check-now", post(trigger_health_check_now))
        .route("/api/samples", get(list_samples))
        .route("/api/samples/{key}/deploy", post(deploy_sample))
        .route("/gateway/{slug}", any(gateway_root))
        .route("/gateway/{slug}/", any(gateway_root))
        .route("/gateway/{slug}/{*subpath}", any(gateway_subpath))
        .merge(swagger)
        .layer(DefaultBodyLimit::max(100 * 1024 * 1024))
        .with_state(state)
}

#[derive(Deserialize)]
pub struct ServiceListQuery {
    pub runtime: Option<String>,
    pub status: Option<String>,
}

#[utoipa::path(
    get,
    path = "/api/services",
    tag = "1. 서비스 레지스트리 & 업로드",
    responses((status = 200, description = "서비스 목록", body = [ServiceResponse]))
)]
async fn list_services(
    State(state): State<SharedState>,
    Query(q): Query<ServiceListQuery>,
) -> Result<Json<Vec<ServiceResponse>>, ApiError> {
    let rows: Vec<ServiceRow> =
        sqlx::query_as("SELECT * FROM services ORDER BY created_at DESC")
            .fetch_all(&state.pm.pool)
            .await
            .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let mut out = Vec::new();
    for svc in rows {
        if let Some(rt) = &q.runtime {
            if !svc.runtime.eq_ignore_ascii_case(rt) {
                continue;
            }
        }
        if let Some(st) = &q.status {
            if !svc.status.eq_ignore_ascii_case(st) {
                continue;
            }
        }
        let pods: Vec<PodRow> = sqlx::query_as(
            "SELECT * FROM pods WHERE service_id = $1 AND status = 'RUNNING' ORDER BY pod_index ASC",
        )
        .bind(&svc.id)
        .fetch_all(&state.pm.pool)
        .await
        .unwrap_or_default();
        out.push(PodManager::build_service_response(svc, pods));
    }
    Ok(Json(out))
}

async fn create_service(
    State(state): State<SharedState>,
    mut multipart: Multipart,
) -> Result<(StatusCode, Json<ServiceResponse>), ApiError> {
    let mut name = String::new();
    let mut runtime: Option<String> = None;
    let mut slug: Option<String> = None;
    let mut description = String::new();
    let mut health_path = "/health".to_string();
    let mut entrypoint: Option<String> = None;
    let mut replicas: i32 = 1;
    let mut lb_strategy = "round_robin".to_string();
    let mut rate_limit_enabled = false;
    let mut rate_limit_rps = 10.0_f64;
    let mut rate_limit_burst: i32 = 20;
    let mut rate_limit_key = "global".to_string();
    let mut auto_start = true;
    let mut filename = "source".to_string();
    let mut raw_bytes: Vec<u8> = Vec::new();

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| ApiError(StatusCode::BAD_REQUEST, e.to_string()))?
    {
        let field_name = field.name().unwrap_or("").to_string();
        if field_name == "file" {
            if let Some(fname) = field.file_name() {
                filename = fname.to_string();
            }
            raw_bytes = field
                .bytes()
                .await
                .map_err(|e| ApiError(StatusCode::BAD_REQUEST, e.to_string()))?
                .to_vec();
        } else {
            let val = field
                .text()
                .await
                .map_err(|e| ApiError(StatusCode::BAD_REQUEST, e.to_string()))?;
            match field_name.as_str() {
                "name" => name = val,
                "runtime" if !val.trim().is_empty() => runtime = Some(val.trim().to_lowercase()),
                "slug" if !val.trim().is_empty() => slug = Some(val.trim().to_string()),
                "description" => description = val,
                "health_path" if !val.trim().is_empty() => health_path = val.trim().to_string(),
                "entrypoint" if !val.trim().is_empty() => entrypoint = Some(val.trim().to_string()),
                "replicas" => replicas = val.trim().parse().unwrap_or(1),
                "lb_strategy" if !val.trim().is_empty() => lb_strategy = val.trim().to_string(),
                "rate_limit_enabled" => rate_limit_enabled = val.trim() == "true" || val.trim() == "1",
                "rate_limit_rps" => rate_limit_rps = val.trim().parse().unwrap_or(10.0),
                "rate_limit_burst" => rate_limit_burst = val.trim().parse().unwrap_or(20),
                "rate_limit_key" if !val.trim().is_empty() => rate_limit_key = val.trim().to_string(),
                "auto_start" => auto_start = val.trim() != "false" && val.trim() != "0",
                _ => {}
            }
        }
    }

    if name.trim().is_empty() {
        return Err(ApiError(StatusCode::BAD_REQUEST, "서비스 이름(name)은 필수입니다.".into()));
    }
    if raw_bytes.is_empty() {
        return Err(ApiError(StatusCode::BAD_REQUEST, "업로드된 파일(file)이 비어 있습니다.".into()));
    }

    let resolved_rt = runtime
        .or_else(|| PodManager::detect_runtime(&filename).map(|s| s.to_string()))
        .ok_or_else(|| ApiError(StatusCode::BAD_REQUEST, "런타임을 감지할 수 없습니다 (python|nodejs|java).".into()))?;

    let svc = state
        .pm
        .create_and_deploy(
            name,
            resolved_rt,
            filename,
            raw_bytes,
            description,
            health_path,
            entrypoint,
            slug,
            replicas,
            lb_strategy,
            rate_limit_enabled,
            rate_limit_rps,
            rate_limit_burst,
            rate_limit_key,
            auto_start,
        )
        .await?;

    Ok((StatusCode::CREATED, Json(svc)))
}

#[utoipa::path(
    get,
    path = "/api/services/{id}",
    tag = "1. 서비스 레지스트리 & 업로드",
    params(("id" = String, Path, description = "Service ID 또는 Slug")),
    responses((status = 200, description = "서비스 상세 정보", body = ServiceDetailResponse))
)]
async fn get_service_detail(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> Result<Json<ServiceDetailResponse>, ApiError> {
    let svc_row = state.pm.find_service(&id).await?;
    let service = state.pm.get_service_response(&svc_row.id).await?;

    let deployments: Vec<DeploymentRow> = sqlx::query_as(
        "SELECT id, service_id, version, filename, entrypoint, status, build_log, created_at, activated_at, stopped_at FROM deployments WHERE service_id = $1 ORDER BY version DESC LIMIT 15",
    )
    .bind(&svc_row.id)
    .fetch_all(&state.pm.pool)
    .await
    .unwrap_or_default();

    let mut recent_health: Vec<HealthLogRow> = sqlx::query_as(
        "SELECT id, service_id, pod_name, is_healthy, status_code, latency_ms, cpu_percent, memory_mb, error_message, checked_at FROM health_logs WHERE service_id = $1 ORDER BY checked_at DESC LIMIT 30",
    )
    .bind(&svc_row.id)
    .fetch_all(&state.pm.pool)
    .await
    .unwrap_or_default();
    recent_health.reverse();

    Ok(Json(ServiceDetailResponse {
        service,
        deployments,
        recent_health,
    }))
}

#[utoipa::path(
    delete,
    path = "/api/services/{id}",
    tag = "1. 서비스 레지스트리 & 업로드",
    params(("id" = String, Path, description = "Service ID 또는 Slug")),
    responses((status = 200, description = "삭제 완료"))
)]
async fn delete_service(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let slug = state.pm.delete_service(&id).await?;
    Ok(Json(serde_json::json!({ "deleted": true, "slug": slug })))
}

async fn hot_swap_deploy(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    mut multipart: Multipart,
) -> Result<Json<ServiceDetailResponse>, ApiError> {
    let svc = state.pm.find_service(&id).await?;
    let mut entrypoint: Option<String> = None;
    let mut filename = svc.entrypoint.clone();
    let mut raw_bytes: Vec<u8> = Vec::new();

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| ApiError(StatusCode::BAD_REQUEST, e.to_string()))?
    {
        let fname = field.name().unwrap_or("").to_string();
        if fname == "file" {
            if let Some(n) = field.file_name() {
                filename = n.to_string();
            }
            raw_bytes = field
                .bytes()
                .await
                .map_err(|e| ApiError(StatusCode::BAD_REQUEST, e.to_string()))?
                .to_vec();
        } else if fname == "entrypoint" {
            let v = field.text().await.unwrap_or_default();
            if !v.trim().is_empty() {
                entrypoint = Some(v.trim().to_string());
            }
        } else if fname == "health_path" {
            let v = field.text().await.unwrap_or_default();
            if !v.trim().is_empty() {
                let hp = if v.trim().starts_with('/') {
                    v.trim().to_string()
                } else {
                    format!("/{}", v.trim())
                };
                let _ = sqlx::query("UPDATE services SET health_path = $1 WHERE id = $2")
                    .bind(&hp)
                    .bind(&svc.id)
                    .execute(&state.pm.pool)
                    .await;
            }
        }
    }

    if raw_bytes.is_empty() {
        return Err(ApiError(StatusCode::BAD_REQUEST, "업로드된 파일이 비어 있습니다.".into()));
    }

    state
        .pm
        .deploy_version(&svc.id, &filename, raw_bytes, entrypoint.as_deref(), true)
        .await?;

    get_service_detail(State(state), Path(svc.id)).await
}

async fn list_deployments(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<DeploymentRow>>, ApiError> {
    let svc = state.pm.find_service(&id).await?;
    let rows: Vec<DeploymentRow> = sqlx::query_as(
        "SELECT id, service_id, version, filename, entrypoint, status, build_log, created_at, activated_at, stopped_at FROM deployments WHERE service_id = $1 ORDER BY version DESC",
    )
    .bind(&svc.id)
    .fetch_all(&state.pm.pool)
    .await
    .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(rows))
}

#[utoipa::path(post, path = "/api/services/{id}/start", tag = "2. 라이프사이클 & Pod 스케일링", params(("id" = String, Path)), responses((status = 200, body = ServiceResponse)))]
async fn start_service(State(state): State<SharedState>, Path(id): Path<String>) -> Result<Json<ServiceResponse>, ApiError> {
    Ok(Json(state.pm.start_service(&id).await?))
}

#[utoipa::path(post, path = "/api/services/{id}/stop", tag = "2. 라이프사이클 & Pod 스케일링", params(("id" = String, Path)), responses((status = 200, body = ServiceResponse)))]
async fn stop_service(State(state): State<SharedState>, Path(id): Path<String>) -> Result<Json<ServiceResponse>, ApiError> {
    Ok(Json(state.pm.stop_service(&id).await?))
}

#[utoipa::path(post, path = "/api/services/{id}/restart", tag = "2. 라이프사이클 & Pod 스케일링", params(("id" = String, Path)), responses((status = 200, body = ServiceResponse)))]
async fn restart_service(State(state): State<SharedState>, Path(id): Path<String>) -> Result<Json<ServiceResponse>, ApiError> {
    Ok(Json(state.pm.restart_service(&id).await?))
}

#[utoipa::path(
    post,
    path = "/api/services/{id}/scale",
    tag = "2. 라이프사이클 & Pod 스케일링",
    params(("id" = String, Path, description = "Service ID 또는 Slug")),
    request_body = ScaleServiceRequest,
    responses((status = 200, description = "N개 격리 Pod 스케일링 완료", body = ServiceResponse))
)]
async fn scale_service(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    Json(req): Json<ScaleServiceRequest>,
) -> Result<Json<ServiceResponse>, ApiError> {
    Ok(Json(state.pm.scale_service(&id, req.replicas).await?))
}

#[utoipa::path(
    get,
    path = "/api/services/{id}/pods",
    tag = "2. 라이프사이클 & Pod 스케일링",
    params(("id" = String, Path, description = "Service ID 또는 Slug")),
    responses((status = 200, description = "실행 중인 격리 Pod 목록", body = [PodRow]))
)]
async fn list_service_pods(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<PodRow>>, ApiError> {
    let svc = state.pm.find_service(&id).await?;
    let pods: Vec<PodRow> = sqlx::query_as(
        "SELECT * FROM pods WHERE service_id = $1 ORDER BY version DESC, pod_index ASC LIMIT 32",
    )
    .bind(&svc.id)
    .fetch_all(&state.pm.pool)
    .await
    .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(pods))
}

#[utoipa::path(
    put,
    path = "/api/services/{id}/balancer",
    tag = "3. 로드밸런서 & Rate Limit",
    params(("id" = String, Path, description = "Service ID 또는 Slug")),
    request_body = UpdateBalancerRequest,
    responses((status = 200, description = "로드밸런싱 전략 변경 완료", body = ServiceResponse))
)]
async fn update_balancer(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateBalancerRequest>,
) -> Result<Json<ServiceResponse>, ApiError> {
    let svc = state.pm.find_service(&id).await?;
    let strategy = LbStrategy::parse(&req.strategy);
    sqlx::query("UPDATE services SET lb_strategy = $1, updated_at = NOW() WHERE id = $2")
        .bind(strategy.as_str())
        .bind(&svc.id)
        .execute(&state.pm.pool)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    if let Some(pool) = state.pm.lb.get(&svc.slug) {
        pool.set_strategy(strategy);
    }
    Ok(Json(state.pm.get_service_response(&svc.id).await?))
}

#[utoipa::path(
    put,
    path = "/api/services/{id}/rate-limit",
    tag = "3. 로드밸런서 & Rate Limit",
    params(("id" = String, Path, description = "Service ID 또는 Slug")),
    request_body = UpdateRateLimitRequest,
    responses((status = 200, description = "API Rate Limit 정책 반영 완료", body = ServiceResponse))
)]
async fn update_rate_limit(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateRateLimitRequest>,
) -> Result<Json<ServiceResponse>, ApiError> {
    let svc = state.pm.find_service(&id).await?;
    let scope = if req.key == "client_ip" { "client_ip" } else { "global" };
    let rps = req.rps.max(0.1);
    let burst = req.burst.max(1);

    sqlx::query(
        "UPDATE services SET rate_limit_enabled = $1, rate_limit_rps = $2, rate_limit_burst = $3, rate_limit_key = $4, updated_at = NOW() WHERE id = $5",
    )
    .bind(req.enabled)
    .bind(rps)
    .bind(burst)
    .bind(scope)
    .bind(&svc.id)
    .execute(&state.pm.pool)
    .await
    .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    state.pm.rl.set_rule(
        &svc.id,
        RateLimitRule {
            enabled: req.enabled,
            rps,
            burst: burst as u32,
            key_scope: scope.to_string(),
        },
    );
    Ok(Json(state.pm.get_service_response(&svc.id).await?))
}

#[derive(Deserialize)]
pub struct HealthQuery {
    pub refresh: Option<bool>,
}

#[utoipa::path(
    get,
    path = "/api/health/overview",
    tag = "4. 헬스 모니터링 & 로그",
    responses((status = 200, description = "전체 서비스/Pod 통합 헬스 요약", body = HealthOverviewResponse))
)]
async fn get_health_overview(
    State(state): State<SharedState>,
    Query(q): Query<HealthQuery>,
) -> Result<Json<HealthOverviewResponse>, ApiError> {
    if q.refresh.unwrap_or(false) {
        state.pm.run_health_check_cycle().await;
    }

    let pg_ver: Option<(String,)> = sqlx::query_as("SELECT version()")
        .fetch_optional(&state.pm.pool)
        .await
        .unwrap_or(None);

    let postgres = PostgresStatusInfo {
        connected: pg_ver.is_some(),
        mode: state.db_mode.clone(),
        version: pg_ver.map(|(v,)| v.split(',').next().unwrap_or(&v).to_string()),
        uri_masked: Some(state.db_uri_masked.clone()),
        error: None,
    };

    let rows: Vec<ServiceRow> =
        sqlx::query_as("SELECT * FROM services ORDER BY created_at DESC")
            .fetch_all(&state.pm.pool)
            .await
            .unwrap_or_default();

    let mut services = Vec::new();
    let mut running = 0;
    let mut healthy = 0;
    let mut unhealthy = 0;
    let mut stopped = 0;
    let mut total_pods = 0;
    let mut healthy_pods = 0;
    let mut total_reqs = 0_i64;
    let mut total_rl_reqs = 0_i64;
    let mut total_cpu = 0.0_f64;
    let mut total_mem = 0.0_f64;
    let mut latencies = Vec::new();

    for svc in rows {
        let pods: Vec<PodRow> = sqlx::query_as(
            "SELECT * FROM pods WHERE service_id = $1 AND status = 'RUNNING' ORDER BY pod_index ASC",
        )
        .bind(&svc.id)
        .fetch_all(&state.pm.pool)
        .await
        .unwrap_or_default();

        let resp = PodManager::build_service_response(svc, pods);
        total_reqs += resp.total_requests;
        total_rl_reqs += resp.rate_limited_requests;

        if resp.status == "RUNNING" {
            running += 1;
            total_pods += resp.running_pods;
            healthy_pods += resp.healthy_pods;
            total_cpu += resp.cpu_percent;
            total_mem += resp.memory_mb;
            if let Some(l) = resp.last_latency_ms {
                latencies.push(l);
            }
            if resp.is_healthy {
                healthy += 1;
            } else {
                unhealthy += 1;
            }
        } else if resp.status == "ERROR" {
            unhealthy += 1;
        } else {
            stopped += 1;
        }
        services.push(resp);
    }

    let avg_latency_ms = if latencies.is_empty() {
        None
    } else {
        Some(((latencies.iter().sum::<f64>() / latencies.len() as f64) * 100.0).round() / 100.0)
    };

    Ok(Json(HealthOverviewResponse {
        engine: "rust-backend (axum + tokio + N-pod-lb + rate-limiter)".to_string(),
        total_services: services.len(),
        running_services: running,
        healthy_services: healthy,
        unhealthy_services: unhealthy,
        stopped_services: stopped,
        total_pods,
        healthy_pods,
        total_gateway_requests: total_reqs,
        total_rate_limited_requests: total_rl_reqs,
        avg_latency_ms,
        total_cpu_percent: (total_cpu * 100.0).round() / 100.0,
        total_memory_mb: (total_mem * 100.0).round() / 100.0,
        postgres,
        services,
    }))
}

#[utoipa::path(post, path = "/api/health/check-now", tag = "4. 헬스 모니터링 & 로그", responses((status = 200, body = HealthOverviewResponse)))]
async fn trigger_health_check_now(State(state): State<SharedState>) -> Result<Json<HealthOverviewResponse>, ApiError> {
    state.pm.run_health_check_cycle().await;
    get_health_overview(State(state), Query(HealthQuery { refresh: Some(false) })).await
}

#[utoipa::path(get, path = "/api/services/{id}/logs", tag = "4. 헬스 모니터링 & 로그", params(("id" = String, Path)), responses((status = 200, body = ServiceLogsResponse)))]
async fn get_service_logs(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> Result<Json<ServiceLogsResponse>, ApiError> {
    let svc = state.pm.find_service(&id).await?;
    let dep: Option<DeploymentRow> = sqlx::query_as(
        "SELECT id, service_id, version, filename, entrypoint, status, build_log, created_at, activated_at, stopped_at FROM deployments WHERE service_id = $1 ORDER BY version DESC LIMIT 1",
    )
    .bind(&svc.id)
    .fetch_optional(&state.pm.pool)
    .await
    .unwrap_or(None);

    let pods: Vec<PodRow> = sqlx::query_as(
        "SELECT * FROM pods WHERE service_id = $1 AND version = $2 ORDER BY pod_index ASC",
    )
    .bind(&svc.id)
    .bind(svc.active_version)
    .fetch_all(&state.pm.pool)
    .await
    .unwrap_or_default();

    let mut pod_logs = Vec::new();
    let mut combined_runtime = String::new();
    for p in pods {
        let txt = PodManager::read_log_tail(std::path::Path::new(&p.log_file), 6000);
        if !txt.is_empty() {
            combined_runtime.push_str(&format!("--- {} (port {}) ---\n{}\n", p.pod_name, p.port, txt));
        }
        pod_logs.push(PodLogItem {
            pod_name: p.pod_name,
            port: p.port,
            status: p.status,
            log: txt,
        });
    }

    Ok(Json(ServiceLogsResponse {
        service_id: svc.id,
        slug: svc.slug,
        active_version: svc.active_version,
        deployment_id: dep.as_ref().map(|d| d.id.clone()),
        build_log: dep.map(|d| d.build_log).unwrap_or_default(),
        runtime_log: combined_runtime,
        pod_logs,
    }))
}

#[utoipa::path(get, path = "/api/samples", tag = "5. 샘플 템플릿 & 게이트웨이 실행", responses((status = 200, body = [SampleTemplateItem])))]
async fn list_samples() -> Json<Vec<SampleTemplateItem>> {
    Json(get_samples())
}

#[derive(Deserialize)]
pub struct DeploySampleQuery {
    pub target_service_id_or_slug: Option<String>,
    pub replicas: Option<i32>,
    pub lb_strategy: Option<String>,
}

#[utoipa::path(
    post,
    path = "/api/samples/{key}/deploy",
    tag = "5. 샘플 템플릿 & 게이트웨이 실행",
    params(("key" = String, Path, description = "python_v1 | python_v2 | nodejs_v1 | java_v1")),
    responses((status = 200, body = ServiceResponse))
)]
async fn deploy_sample(
    State(state): State<SharedState>,
    Path(key): Path<String>,
    Query(q): Query<DeploySampleQuery>,
) -> Result<Json<ServiceResponse>, ApiError> {
    let sample = get_samples()
        .into_iter()
        .find(|s| s.key == key)
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, format!("샘플을 찾을 수 없습니다: {}", key)))?;

    let raw = sample.code.into_bytes();
    if let Some(target) = q.target_service_id_or_slug {
        let svc = state.pm.find_service(&target).await?;
        state
            .pm
            .deploy_version(&svc.id, &sample.filename, raw, None, true)
            .await?;
        return Ok(Json(state.pm.get_service_response(&svc.id).await?));
    }

    let svc = state
        .pm
        .create_and_deploy(
            sample.title.replace(" (v1)", ""),
            sample.runtime,
            sample.filename,
            raw,
            sample.description,
            sample.health_path,
            None,
            None,
            q.replicas.unwrap_or(1),
            q.lb_strategy.unwrap_or_else(|| "round_robin".to_string()),
            false,
            10.0,
            20,
            "global".to_string(),
            true,
        )
        .await?;

    Ok(Json(svc))
}

#[utoipa::path(
    post,
    path = "/api/services/{id}/invoke",
    tag = "5. 샘플 템플릿 & 게이트웨이 실행",
    params(("id" = String, Path)),
    request_body = ServiceInvokeRequest,
    responses((status = 200, body = ServiceInvokeResponse))
)]
async fn invoke_service_structured(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    Json(req): Json<ServiceInvokeRequest>,
) -> Result<Json<ServiceInvokeResponse>, ApiError> {
    let svc = state.pm.find_service(&id).await?;
    let rl = state.pm.rl.check_and_consume(&svc.id, "127.0.0.1");
    if !rl.allowed {
        let _ = sqlx::query("UPDATE services SET rate_limited_requests = rate_limited_requests + 1 WHERE id = $1")
            .bind(&svc.id)
            .execute(&state.pm.pool)
            .await;
        return Err(ApiError(
            StatusCode::TOO_MANY_REQUESTS,
            format!("Rate limit exceeded (limit={}, retry_after={}s)", rl.limit, rl.reset_secs),
        ));
    }

    let pool = state
        .pm
        .lb
        .get(&svc.slug)
        .ok_or_else(|| ApiError(StatusCode::SERVICE_UNAVAILABLE, "실행 중인 Pod가 없습니다.".into()))?;
    let (pod, strategy) = pool
        .select_pod("127.0.0.1")
        .ok_or_else(|| ApiError(StatusCode::SERVICE_UNAVAILABLE, "사용 가능한 Pod가 없습니다.".into()))?;

    let subpath = if req.path.starts_with('/') {
        req.path
    } else {
        format!("/{}", req.path)
    };
    let url = format!("http://127.0.0.1:{}{}", pod.port, subpath);
    let method = req.method.parse::<reqwest::Method>().unwrap_or(reqwest::Method::GET);

    pod.active_conns.fetch_add(1, Ordering::Relaxed);
    let t0 = Instant::now();
    let mut builder = state.pm.http_client.request(method, &url);
    if let Some(qp) = &req.query_params {
        builder = builder.query(qp);
    }
    if let Some(hdrs) = &req.headers {
        for (k, v) in hdrs {
            builder = builder.header(k, v);
        }
    }
    if let Some(body) = &req.json_body {
        builder = builder.json(body);
    }

    let resp = builder.send().await;
    pod.active_conns.fetch_sub(1, Ordering::Relaxed);
    let latency_ms = (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;

    let upstream = resp.map_err(|e| ApiError(StatusCode::BAD_GATEWAY, e.to_string()))?;
    let status_code = upstream.status().as_u16();
    let mut out_headers = HashMap::new();
    for (k, v) in upstream.headers() {
        if let Ok(vs) = v.to_str() {
            out_headers.insert(k.to_string(), vs.to_string());
        }
    }
    let text = upstream.text().await.unwrap_or_default();
    let body = serde_json::from_str(&text).unwrap_or(serde_json::Value::String(text));

    pod.total_requests.fetch_add(1, Ordering::Relaxed);
    let _ = sqlx::query("UPDATE services SET total_requests = total_requests + 1, last_latency_ms = $1 WHERE id = $2")
        .bind(latency_ms)
        .bind(&svc.id)
        .execute(&state.pm.pool)
        .await;
    let _ = sqlx::query("UPDATE pods SET total_requests = total_requests + 1 WHERE id = $1")
        .bind(&pod.pod_id)
        .execute(&state.pm.pool)
        .await;

    let target_url = format!("/gateway/{}{}", svc.slug, subpath);
    Ok(Json(ServiceInvokeResponse {
        service_id: svc.id,
        slug: svc.slug,
        active_version: pod.version,
        pod_name: pod.pod_name.clone(),
        lb_strategy: strategy.as_str().to_string(),
        target_url,
        status_code,
        latency_ms,
        headers: out_headers,
        body,
    }))
}

// ---------------------------------------------------------------------------
// High-Performance Rust Load Balancer + Rate Limiter Reverse Proxy Gateway
// ---------------------------------------------------------------------------
async fn gateway_root(
    State(state): State<SharedState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Path(slug): Path<String>,
    req: Request,
) -> Response {
    proxy_gateway(state, addr, slug, String::new(), req).await
}

async fn gateway_subpath(
    State(state): State<SharedState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Path((slug, subpath)): Path<(String, String)>,
    req: Request,
) -> Response {
    proxy_gateway(state, addr, slug, subpath, req).await
}

async fn proxy_gateway(
    state: SharedState,
    addr: SocketAddr,
    slug: String,
    subpath: String,
    req: Request,
) -> Response {
    let client_ip = req
        .headers()
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| addr.ip().to_string());

    let Some(pool) = state.pm.lb.get(&slug) else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({ "detail": format!("서비스 '{}'가 실행 중이 아니거나 등록되지 않았습니다.", slug) })),
        )
            .into_response();
    };

    // 1. Per-API Rate Limit Check
    let rl = state.pm.rl.check_and_consume(&pool.service_id, &client_ip);
    if !rl.allowed {
        let svc_id = pool.service_id.clone();
        let db = state.pm.pool.clone();
        tokio::spawn(async move {
            let _ = sqlx::query("UPDATE services SET rate_limited_requests = rate_limited_requests + 1 WHERE id = $1")
                .bind(svc_id)
                .execute(&db)
                .await;
        });

        let mut resp = (
            StatusCode::TOO_MANY_REQUESTS,
            Json(serde_json::json!({
                "error": "Too Many Requests",
                "detail": format!("API Rate Limit 초과 (limit={} req burst, retry_after={}s)", rl.limit, rl.reset_secs),
                "service": slug
            })),
        )
            .into_response();
        let hdrs = resp.headers_mut();
        hdrs.insert("Retry-After", HeaderValue::from_str(&rl.reset_secs.to_string()).unwrap());
        hdrs.insert("X-RateLimit-Limit", HeaderValue::from_str(&rl.limit.to_string()).unwrap());
        hdrs.insert("X-RateLimit-Remaining", HeaderValue::from_static("0"));
        hdrs.insert("X-RateLimit-Reset", HeaderValue::from_str(&rl.reset_secs.to_string()).unwrap());
        return resp;
    }

    // 2. Load Balancer Pod Selection with immediate unhealthy marking & failover retry
    let clean_sub = subpath.trim_start_matches('/');
    let method = req.method().clone();
    let req_headers = req.headers().clone();
    let query_str = req.uri().query().map(|q| q.to_string());
    let body_bytes = match axum::body::to_bytes(req.into_body(), 16 * 1024 * 1024).await {
        Ok(b) => b,
        Err(e) => {
            return (StatusCode::BAD_REQUEST, format!("Body read error: {}", e)).into_response();
        }
    };
    let reqwest_method = reqwest::Method::from_bytes(method.as_str().as_bytes()).unwrap_or(reqwest::Method::GET);

    let max_attempts = pool.pod_count().max(1);
    let mut tried_ids: Vec<String> = Vec::with_capacity(max_attempts);
    let mut chosen_pod = None;
    let mut chosen_strategy = LbStrategy::RoundRobin;
    let mut upstream_opt = None;
    let mut latency_ms = 0.0_f64;
    let mut last_err_msg: Option<String> = None;

    for _ in 0..max_attempts {
        let Some((pod, strategy)) = pool.select_pod_excluding(&client_ip, &tried_ids) else {
            break;
        };

        let mut target_url = format!("http://127.0.0.1:{}/{}", pod.port, clean_sub);
        if let Some(ref q) = query_str {
            target_url.push('?');
            target_url.push_str(q);
        }

        let mut upstream_req = state.pm.http_client.request(reqwest_method.clone(), &target_url);
        for (k, v) in &req_headers {
            let lower = k.as_str().to_lowercase();
            if matches!(lower.as_str(), "host" | "connection" | "content-length" | "transfer-encoding") {
                continue;
            }
            if let Ok(val) = v.to_str() {
                upstream_req = upstream_req.header(k.as_str(), val);
            }
        }
        if !body_bytes.is_empty() && method != Method::GET && method != Method::HEAD {
            upstream_req = upstream_req.body(body_bytes.clone());
        }

        pod.active_conns.fetch_add(1, Ordering::Relaxed);
        let t0 = Instant::now();
        let res = upstream_req.send().await;
        pod.active_conns.fetch_sub(1, Ordering::Relaxed);
        latency_ms = (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;

        match res {
            Ok(r) => {
                chosen_pod = Some(pod);
                chosen_strategy = strategy;
                upstream_opt = Some(r);
                break;
            }
            Err(e) => {
                // Immediately mark this Pod unhealthy and failover to another healthy Pod
                pool.set_pod_health(&pod.pod_id, false);
                let err_detail = format!("Pod '{}' 프록시 오류: {}", pod.pod_name, e);
                last_err_msg = Some(err_detail.clone());
                tried_ids.push(pod.pod_id.clone());

                let failed_pod_id = pod.pod_id.clone();
                let db = state.pm.pool.clone();
                tokio::spawn(async move {
                    let _ = sqlx::query(
                        "UPDATE pods SET is_healthy = FALSE, last_checked_at = NOW(), last_error = $1 WHERE id = $2",
                    )
                    .bind(&err_detail)
                    .bind(&failed_pod_id)
                    .execute(&db)
                    .await;
                });
            }
        }
    }

    let (Some(pod), Some(upstream)) = (chosen_pod, upstream_opt) else {
        return if let Some(msg) = last_err_msg {
            (
                StatusCode::BAD_GATEWAY,
                Json(serde_json::json!({ "detail": msg })),
            )
                .into_response()
        } else {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(serde_json::json!({ "detail": format!("서비스 '{}'에 사용 가능한 Pod가 없습니다.", slug) })),
            )
                .into_response()
        };
    };
    let strategy = chosen_strategy;

    pod.total_requests.fetch_add(1, Ordering::Relaxed);

    // Async metrics update in PostgreSQL without blocking proxy response
    let svc_id = pool.service_id.clone();
    let pod_id = pod.pod_id.clone();
    let db = state.pm.pool.clone();
    tokio::spawn(async move {
        let _ = sqlx::query("UPDATE services SET total_requests = total_requests + 1, last_latency_ms = $1 WHERE id = $2")
            .bind(latency_ms)
            .bind(&svc_id)
            .execute(&db)
            .await;
        let _ = sqlx::query("UPDATE pods SET total_requests = total_requests + 1 WHERE id = $1")
            .bind(&pod_id)
            .execute(&db)
            .await;
    });

    let status = StatusCode::from_u16(upstream.status().as_u16()).unwrap_or(StatusCode::OK);
    let mut resp_headers = HeaderMap::new();
    for (k, v) in upstream.headers() {
        let lower = k.as_str().to_lowercase();
        if matches!(lower.as_str(), "content-encoding" | "transfer-encoding" | "content-length" | "connection") {
            continue;
        }
        if let (Ok(hn), Ok(hv)) = (HeaderName::from_bytes(k.as_str().as_bytes()), HeaderValue::from_bytes(v.as_bytes())) {
            resp_headers.insert(hn, hv);
        }
    }

    // Attach Load Balancer & Rate Limit observability headers
    resp_headers.insert("X-Portal-Engine", HeaderValue::from_static("rust-backend"));
    resp_headers.insert("X-Portal-Service", HeaderValue::from_str(&slug).unwrap());
    resp_headers.insert("X-Portal-Version", HeaderValue::from_str(&pod.version.to_string()).unwrap());
    resp_headers.insert("X-LB-Strategy", HeaderValue::from_str(strategy.as_str()).unwrap());
    resp_headers.insert("X-LB-Pod", HeaderValue::from_str(&pod.pod_name).unwrap());
    resp_headers.insert("X-LB-Upstream-Port", HeaderValue::from_str(&pod.port.to_string()).unwrap());
    resp_headers.insert("X-Portal-Latency-Ms", HeaderValue::from_str(&latency_ms.to_string()).unwrap());

    if rl.limit > 0 {
        resp_headers.insert("X-RateLimit-Limit", HeaderValue::from_str(&rl.limit.to_string()).unwrap());
        resp_headers.insert("X-RateLimit-Remaining", HeaderValue::from_str(&rl.remaining.to_string()).unwrap());
        resp_headers.insert("X-RateLimit-Reset", HeaderValue::from_str(&rl.reset_secs.to_string()).unwrap());
    }

    let bytes = upstream.bytes().await.unwrap_or_default();
    let mut response = Response::new(Body::from(bytes));
    *response.status_mut() = status;
    *response.headers_mut() = resp_headers;
    response
}
