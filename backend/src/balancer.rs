use dashmap::DashMap;
use rand::Rng;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LbStrategy {
    RoundRobin,
    LeastConnections,
    Random,
    IpHash,
}

impl LbStrategy {
    pub fn parse(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "least_connections" | "least-connections" | "least_conn" => Self::LeastConnections,
            "random" => Self::Random,
            "ip_hash" | "ip-hash" => Self::IpHash,
            _ => Self::RoundRobin,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::RoundRobin => "round_robin",
            Self::LeastConnections => "least_connections",
            Self::Random => "random",
            Self::IpHash => "ip_hash",
        }
    }
}

#[derive(Debug)]
pub struct PodEndpoint {
    pub pod_id: String,
    pub pod_name: String,
    pub port: u16,
    pub version: i32,
    pub healthy: AtomicBool,
    pub active_conns: AtomicI64,
    pub total_requests: AtomicI64,
}

impl PodEndpoint {
    pub fn new(pod_id: String, pod_name: String, _pod_index: i32, port: u16, version: i32) -> Self {
        Self {
            pod_id,
            pod_name,
            port,
            version,
            healthy: AtomicBool::new(true),
            active_conns: AtomicI64::new(0),
            total_requests: AtomicI64::new(0),
        }
    }
}

pub struct ServicePool {
    pub service_id: String,
    pub strategy: std::sync::RwLock<LbStrategy>,
    pub pods: std::sync::RwLock<Vec<Arc<PodEndpoint>>>,
    pub rr_counter: AtomicUsize,
}

impl ServicePool {
    pub fn new(service_id: String, _slug: String, strategy: LbStrategy) -> Self {
        Self {
            service_id,
            strategy: std::sync::RwLock::new(strategy),
            pods: std::sync::RwLock::new(Vec::new()),
            rr_counter: AtomicUsize::new(0),
        }
    }

    pub fn replace_pods(&self, new_pods: Vec<Arc<PodEndpoint>>) {
        let mut guard = self.pods.write().unwrap();
        *guard = new_pods;
    }

    pub fn add_pod(&self, pod: Arc<PodEndpoint>) {
        let mut guard = self.pods.write().unwrap();
        guard.push(pod);
    }

    pub fn remove_pod_by_id(&self, pod_id: &str) {
        let mut guard = self.pods.write().unwrap();
        guard.retain(|p| p.pod_id != pod_id);
    }

    pub fn set_strategy(&self, strategy: LbStrategy) {
        let mut guard = self.strategy.write().unwrap();
        *guard = strategy;
    }

    pub fn set_pod_health(&self, pod_id: &str, is_healthy: bool) {
        let guard = self.pods.read().unwrap();
        for pod in guard.iter() {
            if pod.pod_id == pod_id {
                pod.healthy.store(is_healthy, Ordering::Relaxed);
                break;
            }
        }
    }

    pub fn pod_count(&self) -> usize {
        self.pods.read().unwrap().len()
    }

    pub fn replace_pod_endpoint(&self, endpoint: Arc<PodEndpoint>) {
        let mut guard = self.pods.write().unwrap();
        if let Some(slot) = guard.iter_mut().find(|p| p.pod_id == endpoint.pod_id) {
            *slot = endpoint;
        } else {
            guard.push(endpoint);
        }
    }

    pub fn select_pod(&self, client_ip: &str) -> Option<(Arc<PodEndpoint>, LbStrategy)> {
        self.select_pod_excluding(client_ip, &[])
    }

    pub fn select_pod_excluding(
        &self,
        client_ip: &str,
        excluded_ids: &[String],
    ) -> Option<(Arc<PodEndpoint>, LbStrategy)> {
        let strategy = *self.strategy.read().unwrap();
        let guard = self.pods.read().unwrap();
        let remaining: Vec<Arc<PodEndpoint>> = guard
            .iter()
            .filter(|p| !excluded_ids.iter().any(|ex| ex == &p.pod_id))
            .cloned()
            .collect();
        if remaining.is_empty() {
            return None;
        }

        let healthy: Vec<Arc<PodEndpoint>> = remaining
            .iter()
            .filter(|p| p.healthy.load(Ordering::Relaxed))
            .cloned()
            .collect();

        // Circuit-breaker preference: use healthy pods; if none are marked healthy yet, fallback to remaining
        let candidates: Vec<Arc<PodEndpoint>> = if healthy.is_empty() {
            remaining
        } else {
            healthy
        };

        let chosen = match strategy {
            LbStrategy::RoundRobin => {
                let idx = self.rr_counter.fetch_add(1, Ordering::Relaxed) % candidates.len();
                candidates[idx].clone()
            }
            LbStrategy::LeastConnections => candidates
                .iter()
                .min_by_key(|p| {
                    (
                        p.active_conns.load(Ordering::Relaxed),
                        p.total_requests.load(Ordering::Relaxed),
                    )
                })
                .cloned()?,
            LbStrategy::Random => {
                let idx = rand::thread_rng().gen_range(0..candidates.len());
                candidates[idx].clone()
            }
            LbStrategy::IpHash => {
                let mut hasher = DefaultHasher::new();
                client_ip.hash(&mut hasher);
                let idx = (hasher.finish() as usize) % candidates.len();
                candidates[idx].clone()
            }
        };

        Some((chosen, strategy))
    }
}

pub struct LoadBalancerRegistry {
    pools_by_slug: DashMap<String, Arc<ServicePool>>,
}

impl LoadBalancerRegistry {
    pub fn new() -> Self {
        Self {
            pools_by_slug: DashMap::new(),
        }
    }

    pub fn get_or_create(&self, service_id: &str, slug: &str, strategy: &str) -> Arc<ServicePool> {
        if let Some(existing) = self.pools_by_slug.get(slug) {
            return existing.clone();
        }
        let pool = Arc::new(ServicePool::new(
            service_id.to_string(),
            slug.to_string(),
            LbStrategy::parse(strategy),
        ));
        self.pools_by_slug.insert(slug.to_string(), pool.clone());
        pool
    }

    pub fn get(&self, slug: &str) -> Option<Arc<ServicePool>> {
        self.pools_by_slug.get(slug).map(|v| v.clone())
    }

    pub fn remove(&self, slug: &str) {
        self.pools_by_slug.remove(slug);
    }
}

// ---------------------------------------------------------------------------
// Per-API Token Bucket Rate Limiter
// ---------------------------------------------------------------------------
#[derive(Debug, Clone)]
pub struct RateLimitRule {
    pub enabled: bool,
    pub rps: f64,
    pub burst: u32,
    pub key_scope: String, // "global" | "client_ip"
}

impl Default for RateLimitRule {
    fn default() -> Self {
        Self {
            enabled: false,
            rps: 10.0,
            burst: 20,
            key_scope: "global".to_string(),
        }
    }
}

#[derive(Debug)]
struct TokenBucket {
    tokens: f64,
    last_refill: Instant,
}

#[derive(Debug, Clone)]
pub struct RateLimitDecision {
    pub allowed: bool,
    pub limit: u32,
    pub remaining: u32,
    pub reset_secs: u64,
}

pub struct RateLimiterRegistry {
    rules: DashMap<String, RateLimitRule>,
    buckets: DashMap<String, TokenBucket>,
}

impl RateLimiterRegistry {
    pub fn new() -> Self {
        Self {
            rules: DashMap::new(),
            buckets: DashMap::new(),
        }
    }

    pub fn set_rule(&self, service_id: &str, rule: RateLimitRule) {
        self.rules.insert(service_id.to_string(), rule);
        // Reset buckets for this service when rule changes so new limits apply immediately
        let prefix = format!("{}:", service_id);
        self.buckets.retain(|k, _| !k.starts_with(&prefix));
    }

    pub fn remove_service(&self, service_id: &str) {
        self.rules.remove(service_id);
        let prefix = format!("{}:", service_id);
        self.buckets.retain(|k, _| !k.starts_with(&prefix));
    }

    pub fn check_and_consume(&self, service_id: &str, client_ip: &str) -> RateLimitDecision {
        let Some(rule) = self.rules.get(service_id).map(|r| r.clone()) else {
            return RateLimitDecision {
                allowed: true,
                limit: 0,
                remaining: 0,
                reset_secs: 0,
            };
        };

        if !rule.enabled || rule.rps <= 0.0 || rule.burst == 0 {
            return RateLimitDecision {
                allowed: true,
                limit: 0,
                remaining: 0,
                reset_secs: 0,
            };
        }

        let bucket_key = if rule.key_scope == "client_ip" {
            format!("{}:ip:{}", service_id, client_ip)
        } else {
            format!("{}:global", service_id)
        };

        let capacity = rule.burst as f64;
        let now = Instant::now();

        let mut entry = self.buckets.entry(bucket_key).or_insert_with(|| TokenBucket {
            tokens: capacity,
            last_refill: now,
        });

        let elapsed = now.duration_since(entry.last_refill).as_secs_f64();
        if elapsed > 0.0 {
            entry.tokens = (entry.tokens + elapsed * rule.rps).min(capacity);
            entry.last_refill = now;
        }

        if entry.tokens >= 1.0 {
            entry.tokens -= 1.0;
            let remaining = entry.tokens.floor() as u32;
            let deficit = capacity - entry.tokens;
            let reset_secs = (deficit / rule.rps).ceil().max(1.0) as u64;
            RateLimitDecision {
                allowed: true,
                limit: rule.burst,
                remaining,
                reset_secs,
            }
        } else {
            let wait_secs = ((1.0 - entry.tokens) / rule.rps).ceil().max(1.0) as u64;
            RateLimitDecision {
                allowed: false,
                limit: rule.burst,
                remaining: 0,
                reset_secs: wait_secs,
            }
        }
    }
}
