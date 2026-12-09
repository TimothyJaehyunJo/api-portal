use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, ToSchema)]
pub struct ServiceRow {
    pub id: String,
    pub name: String,
    pub slug: String,
    pub description: String,
    pub runtime: String,
    pub entrypoint: String,
    pub health_path: String,
    pub status: String,
    pub active_version: i32,
    pub active_deployment_id: Option<String>,
    pub replicas: i32,
    pub lb_strategy: String,
    pub rate_limit_enabled: bool,
    pub rate_limit_rps: f64,
    pub rate_limit_burst: i32,
    pub rate_limit_key: String,
    pub is_healthy: bool,
    pub last_latency_ms: Option<f64>,
    pub cpu_percent: f64,
    pub memory_mb: f64,
    pub last_checked_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub total_requests: i64,
    pub rate_limited_requests: i64,
    pub started_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, ToSchema)]
pub struct DeploymentRow {
    pub id: String,
    pub service_id: String,
    pub version: i32,
    pub filename: String,
    pub entrypoint: String,
    pub status: String,
    pub build_log: String,
    pub created_at: DateTime<Utc>,
    pub activated_at: Option<DateTime<Utc>>,
    pub stopped_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, ToSchema)]
pub struct PodRow {
    pub id: String,
    pub service_id: String,
    pub deployment_id: String,
    pub version: i32,
    pub pod_index: i32,
    pub pod_name: String,
    pub pod_dir: String,
    pub log_file: String,
    pub port: i32,
    pub pid: Option<i64>,
    pub status: String,
    pub is_healthy: bool,
    pub last_latency_ms: Option<f64>,
    pub cpu_percent: f64,
    pub memory_mb: f64,
    pub total_requests: i64,
    pub active_connections: i32,
    pub last_checked_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub created_at: DateTime<Utc>,
    pub stopped_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, ToSchema)]
pub struct HealthLogRow {
    pub id: i64,
    pub service_id: String,
    pub pod_name: String,
    pub is_healthy: bool,
    pub status_code: Option<i32>,
    pub latency_ms: Option<f64>,
    pub cpu_percent: f64,
    pub memory_mb: f64,
    pub error_message: Option<String>,
    pub checked_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ServiceResponse {
    pub id: String,
    pub name: String,
    pub slug: String,
    pub description: String,
    pub runtime: String,
    pub entrypoint: String,
    pub health_path: String,
    pub status: String,
    pub active_version: i32,
    pub active_deployment_id: Option<String>,
    pub replicas: i32,
    pub running_pods: usize,
    pub healthy_pods: usize,
    pub lb_strategy: String,
    pub rate_limit_enabled: bool,
    pub rate_limit_rps: f64,
    pub rate_limit_burst: i32,
    pub rate_limit_key: String,
    pub active_port: Option<i32>,
    pub active_pid: Option<i64>,
    pub is_healthy: bool,
    pub last_latency_ms: Option<f64>,
    pub cpu_percent: f64,
    pub memory_mb: f64,
    pub last_checked_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub total_requests: i64,
    pub rate_limited_requests: i64,
    pub started_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub gateway_url: String,
    pub uptime_seconds: Option<f64>,
    pub pods: Vec<PodRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ServiceDetailResponse {
    #[serde(flatten)]
    pub service: ServiceResponse,
    pub deployments: Vec<DeploymentRow>,
    pub recent_health: Vec<HealthLogRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PostgresStatusInfo {
    pub connected: bool,
    pub mode: String,
    pub version: Option<String>,
    pub uri_masked: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct HealthOverviewResponse {
    pub engine: String,
    pub total_services: usize,
    pub running_services: usize,
    pub healthy_services: usize,
    pub unhealthy_services: usize,
    pub stopped_services: usize,
    pub total_pods: usize,
    pub healthy_pods: usize,
    pub total_gateway_requests: i64,
    pub total_rate_limited_requests: i64,
    pub avg_latency_ms: Option<f64>,
    pub total_cpu_percent: f64,
    pub total_memory_mb: f64,
    pub postgres: PostgresStatusInfo,
    pub services: Vec<ServiceResponse>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ScaleServiceRequest {
    /// Target number of isolated Pods (1..16)
    pub replicas: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UpdateBalancerRequest {
    /// Load balancing strategy: round_robin | least_connections | random | ip_hash
    pub strategy: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UpdateRateLimitRequest {
    pub enabled: bool,
    /// Refill rate in requests per second (e.g., 5.0 = 5 req/sec)
    pub rps: f64,
    /// Maximum burst bucket capacity (e.g., 10)
    pub burst: i32,
    /// Scope: "global" (per service) or "client_ip" (per caller IP)
    #[serde(default = "default_rl_key")]
    pub key: String,
}

fn default_rl_key() -> String {
    "global".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ServiceInvokeRequest {
    pub method: String,
    #[serde(default = "default_path")]
    pub path: String,
    pub query_params: Option<std::collections::HashMap<String, String>>,
    pub headers: Option<std::collections::HashMap<String, String>>,
    pub json_body: Option<serde_json::Value>,
}

fn default_path() -> String {
    "/".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ServiceInvokeResponse {
    pub service_id: String,
    pub slug: String,
    pub active_version: i32,
    pub pod_name: String,
    pub lb_strategy: String,
    pub target_url: String,
    pub status_code: u16,
    pub latency_ms: f64,
    pub headers: std::collections::HashMap<String, String>,
    pub body: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ServiceLogsResponse {
    pub service_id: String,
    pub slug: String,
    pub active_version: i32,
    pub deployment_id: Option<String>,
    pub build_log: String,
    pub runtime_log: String,
    pub pod_logs: Vec<PodLogItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PodLogItem {
    pub pod_name: String,
    pub port: i32,
    pub status: String,
    pub log: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SampleTemplateItem {
    pub key: String,
    pub title: String,
    pub runtime: String,
    pub filename: String,
    pub health_path: String,
    pub description: String,
    pub version_tag: String,
    pub code: String,
}
