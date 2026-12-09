use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Config {
    pub host: String,
    pub port: u16,
    pub base_dir: PathBuf,
    pub data_dir: PathBuf,
    pub pods_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub pgdata_dir: PathBuf,
    pub hooks_dir: PathBuf,
    pub frontend_dist: PathBuf,
    pub database_url: Option<String>,
    pub embedded_pg_port: u16,
    pub pod_port_min: u16,
    pub pod_port_max: u16,
    pub health_check_interval_sec: u64,
    pub startup_timeout_sec: f64,
    pub drain_grace_ms: u64,
}

impl Config {
    pub fn from_env() -> Self {
        let exe_dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        // Resolve project root whether launched from e:\AI\api-portal or e:\AI\api-portal\backend2
        let base_dir = if exe_dir.ends_with("backend") {
            exe_dir.parent().unwrap_or(&exe_dir).to_path_buf()
        } else {
            exe_dir
        };

        let data_dir = base_dir.join("data");
        let pods_dir = data_dir.join("pods");
        let logs_dir = data_dir.join("logs").join("pods");
        let pgdata_dir = data_dir.join("pgdata2");
        let hooks_dir = data_dir.join("hooks");
        let frontend_dist = base_dir.join("frontend").join("dist");

        for dir in [&data_dir, &pods_dir, &logs_dir, &hooks_dir] {
            let _ = std::fs::create_dir_all(dir);
        }

        let port = std::env::var("PORT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(8800);

        let embedded_pg_port = std::env::var("EMBEDDED_PG_PORT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(55432);

        Self {
            host: std::env::var("HOST").unwrap_or_else(|_| "0.0.0.0".to_string()),
            port,
            base_dir,
            data_dir,
            pods_dir,
            logs_dir,
            pgdata_dir,
            hooks_dir,
            frontend_dist,
            database_url: std::env::var("DATABASE_URL").ok().filter(|s| !s.is_empty()),
            embedded_pg_port,
            pod_port_min: 20000,
            pod_port_max: 20999,
            health_check_interval_sec: 8,
            startup_timeout_sec: 35.0,
            drain_grace_ms: 1500,
        }
    }
}
