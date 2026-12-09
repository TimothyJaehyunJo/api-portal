use chrono::Utc;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{Barrier, Mutex};

#[derive(Serialize)]
struct ServiceStressResult {
    slug: String,
    name: String,
    runtime: String,
    running_pods: usize,
    lb_strategy: String,
    concurrent_users: usize,
    requests_per_user: usize,
    total_requests: usize,
    success_2xx: usize,
    status_429: usize,
    status_5xx: usize,
    other_status: usize,
    transport_errors: usize,
    error_samples: Vec<String>,
    duration_sec: f64,
    rps: f64,
    throughput_mbps: f64,
    min_ms: f64,
    avg_ms: f64,
    p50_ms: f64,
    p90_ms: f64,
    p95_ms: f64,
    p99_ms: f64,
    max_ms: f64,
    pod_distribution: HashMap<String, usize>,
    latency_histogram: Vec<(String, usize)>,
}

#[derive(Serialize)]
struct FullReport {
    generated_at: String,
    target_base_url: String,
    concurrent_users: usize,
    requests_per_user: usize,
    services: Vec<ServiceStressResult>,
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

#[tokio::main(flavor = "multi_thread", worker_threads = 16)]
async fn main() -> anyhow::Result<()> {
    let base_url = std::env::var("PORTAL_URL").unwrap_or_else(|_| "http://127.0.0.1:8800".to_string());
    let concurrent_users: usize = std::env::var("CONCURRENT_USERS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(5000);
    let requests_per_user: usize = std::env::var("REQUESTS_PER_USER")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(6);

    let client = reqwest::Client::builder()
        .pool_max_idle_per_host(1024)
        .pool_idle_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(20))
        .connect_timeout(Duration::from_secs(10))
        .build()?;

    let ov: serde_json::Value = client
        .get(format!("{}/api/health/overview", base_url))
        .send()
        .await?
        .json()
        .await?;

    let services = ov["services"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|s| s["status"].as_str() == Some("RUNNING"))
        .collect::<Vec<_>>();

    println!(
        "=== Starting 5,000-VU Stress Test against {} ({} running services) ===",
        base_url,
        services.len()
    );

    let mut results = Vec::new();

    for svc in services {
        let slug = svc["slug"].as_str().unwrap_or("").to_string();
        let name = svc["name"].as_str().unwrap_or("").to_string();
        let runtime = svc["runtime"].as_str().unwrap_or("").to_string();
        let running_pods = svc["running_pods"].as_u64().unwrap_or(1) as usize;
        let lb_strategy = svc["lb_strategy"].as_str().unwrap_or("round_robin").to_string();
        let target_url = format!("{}/gateway/{}/", base_url, slug);

        // Warmup
        for _ in 0..60 {
            let _ = client.get(&target_url).send().await;
        }

        println!(
            "\n--> Testing '{}' ({}, {} Pods, LB={}) with {} concurrent users x {} reqs = {} total...",
            slug,
            runtime,
            running_pods,
            lb_strategy,
            concurrent_users,
            requests_per_user,
            concurrent_users * requests_per_user
        );

        let barrier = Arc::new(Barrier::new(concurrent_users + 1));
        let latencies = Arc::new(Mutex::new(Vec::with_capacity(concurrent_users * requests_per_user)));
        let pods_map = Arc::new(Mutex::new(HashMap::<String, usize>::new()));
        let err_samples = Arc::new(Mutex::new(Vec::<String>::new()));

        let s_2xx = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let s_429 = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let s_5xx = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let s_other = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let s_terr = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let total_bytes = Arc::new(std::sync::atomic::AtomicU64::new(0));

        let mut handles = Vec::with_capacity(concurrent_users);
        for _ in 0..concurrent_users {
            let c = client.clone();
            let u = target_url.clone();
            let b = barrier.clone();
            let lats = latencies.clone();
            let pm = pods_map.clone();
            let errs = err_samples.clone();
            let c2 = s_2xx.clone();
            let c429 = s_429.clone();
            let c5 = s_5xx.clone();
            let co = s_other.clone();
            let ct = s_terr.clone();
            let tb = total_bytes.clone();

            handles.push(tokio::spawn(async move {
                b.wait().await;
                let mut local_lats = Vec::with_capacity(requests_per_user);
                let mut local_pods: HashMap<String, usize> = HashMap::new();

                for _ in 0..requests_per_user {
                    let t0 = Instant::now();
                    match c.get(&u).send().await {
                        Ok(resp) => {
                            let code = resp.status().as_u16();
                            if let Some(pod_hdr) = resp.headers().get("x-lb-pod").and_then(|v| v.to_str().ok()) {
                                *local_pods.entry(pod_hdr.to_string()).or_insert(0) += 1;
                            }
                            let bytes = resp.bytes().await.map(|b| b.len() as u64).unwrap_or(0);
                            tb.fetch_add(bytes, std::sync::atomic::Ordering::Relaxed);
                            let ms = t0.elapsed().as_secs_f64() * 1000.0;
                            local_lats.push(ms);

                            if (200..300).contains(&code) {
                                c2.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            } else if code == 429 {
                                c429.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            } else if code >= 500 {
                                c5.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            } else {
                                co.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            }
                        }
                        Err(e) => {
                            let ms = t0.elapsed().as_secs_f64() * 1000.0;
                            local_lats.push(ms);
                            ct.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            let mut eg = errs.lock().await;
                            if eg.len() < 5 {
                                eg.push(e.to_string());
                            }
                        }
                    }
                }

                {
                    let mut lg = lats.lock().await;
                    lg.extend(local_lats);
                }
                {
                    let mut pg = pm.lock().await;
                    for (k, v) in local_pods {
                        *pg.entry(k).or_insert(0) += v;
                    }
                }
            }));
        }

        let t_start = Instant::now();
        barrier.wait().await;
        for h in handles {
            let _ = h.await;
        }
        let duration_sec = t_start.elapsed().as_secs_f64();

        let mut lats_vec = latencies.lock().await.clone();
        lats_vec.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

        let total_requests = concurrent_users * requests_per_user;
        let sum_ms: f64 = lats_vec.iter().sum();
        let avg_ms = if lats_vec.is_empty() { 0.0 } else { sum_ms / lats_vec.len() as f64 };
        let rps = total_requests as f64 / duration_sec;
        let mb = total_bytes.load(std::sync::atomic::Ordering::Relaxed) as f64 / (1024.0 * 1024.0);
        let throughput_mbps = mb / duration_sec;

        // Histogram buckets
        let buckets = [
            ("< 50ms", 0.0, 50.0),
            ("50-150ms", 50.0, 150.0),
            ("150-300ms", 150.0, 300.0),
            ("300-600ms", 300.0, 600.0),
            ("600-1200ms", 600.0, 1200.0),
            (">= 1200ms", 1200.0, f64::INFINITY),
        ];
        let mut hist = Vec::new();
        for (label, lo, hi) in buckets {
            let cnt = lats_vec.iter().filter(|&&x| x >= lo && x < hi).count();
            hist.push((label.to_string(), cnt));
        }

        let res = ServiceStressResult {
            slug: slug.clone(),
            name,
            runtime,
            running_pods,
            lb_strategy,
            concurrent_users,
            requests_per_user,
            total_requests,
            success_2xx: s_2xx.load(std::sync::atomic::Ordering::Relaxed),
            status_429: s_429.load(std::sync::atomic::Ordering::Relaxed),
            status_5xx: s_5xx.load(std::sync::atomic::Ordering::Relaxed),
            other_status: s_other.load(std::sync::atomic::Ordering::Relaxed),
            transport_errors: s_terr.load(std::sync::atomic::Ordering::Relaxed),
            error_samples: err_samples.lock().await.clone(),
            duration_sec: (duration_sec * 100.0).round() / 100.0,
            rps: (rps * 100.0).round() / 100.0,
            throughput_mbps: (throughput_mbps * 1000.0).round() / 1000.0,
            min_ms: (lats_vec.first().copied().unwrap_or(0.0) * 100.0).round() / 100.0,
            avg_ms: (avg_ms * 100.0).round() / 100.0,
            p50_ms: (percentile(&lats_vec, 0.50) * 100.0).round() / 100.0,
            p90_ms: (percentile(&lats_vec, 0.90) * 100.0).round() / 100.0,
            p95_ms: (percentile(&lats_vec, 0.95) * 100.0).round() / 100.0,
            p99_ms: (percentile(&lats_vec, 0.99) * 100.0).round() / 100.0,
            max_ms: (lats_vec.last().copied().unwrap_or(0.0) * 100.0).round() / 100.0,
            pod_distribution: pods_map.lock().await.clone(),
            latency_histogram: hist,
        };

        println!(
            "    [DONE] {} -> {:.1} req/s | 2xx={}/{} | p50={:.1}ms p95={:.1}ms p99={:.1}ms | pods={:?}",
            res.slug, res.rps, res.success_2xx, res.total_requests, res.p50_ms, res.p95_ms, res.p99_ms, res.pod_distribution
        );
        results.push(res);

        // Short cooldown between services so PostgreSQL async writes settle
        tokio::time::sleep(Duration::from_secs(2)).await;
    }

    let report = FullReport {
        generated_at: Utc::now().to_rfc3339(),
        target_base_url: base_url,
        concurrent_users,
        requests_per_user,
        services: results,
    };

    let out_path = std::env::var("OUT_JSON").unwrap_or_else(|_| "../stress_results.json".to_string());
    std::fs::write(&out_path, serde_json::to_string_pretty(&report)?)?;
    println!("\nSaved raw stress test results to {}", out_path);
    Ok(())
}
