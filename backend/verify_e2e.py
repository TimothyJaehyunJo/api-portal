"""
End-to-end verification for Rust backend2 (http://127.0.0.1:8900):
1. PostgreSQL 16 Registry connectivity
2. Multi-runtime (Python, Node.js, Java) N-Pod isolated deployment (replicas=3)
3. Load Balancer distribution verification (round_robin, ip_hash, least_connections)
4. Per-API Rate Limiting (Token Bucket -> HTTP 429 Too Many Requests, isolated per API)
5. Live Pod Scaling (3 -> 4 -> 2 pods)
6. Zero-Downtime Blue-Green N-Pod Hot-Swap under continuous load
7. Swagger UI (/docs) & OpenAPI (/openapi.json)
"""
import asyncio
from collections import Counter
import sys
import httpx

BASE_URL = "http://127.0.0.1:8800"


async def main() -> None:
    async with httpx.AsyncClient(base_url=BASE_URL, timeout=60.0) as client:
        # 1. Health & PostgreSQL check
        r = await client.get("/api/health/overview")
        r.raise_for_status()
        ov = r.json()
        assert ov["postgres"]["connected"] is True, ov
        print(f"[PASS] Rust backend2 + PostgreSQL Registry connected: {ov['postgres']['version']}")

        # Clean prior test services
        for s in ov["services"]:
            if s["slug"] in ("rust-py-pods", "rust-node-pods", "rust-java-pods"):
                await client.delete(f"/api/services/{s['id']}")

        samples = {s["key"]: s for s in (await client.get("/api/samples")).json()}

        # 2. Deploy Python (3 isolated pods), Node.js (3 isolated pods), Java (2 isolated pods)
        deployments = [
            ("Python Pod Service", "rust-py-pods", "python", samples["python_v1"], 3),
            ("Node.js Pod Service", "rust-node-pods", "nodejs", samples["nodejs_v1"], 3),
            ("Java Pod Service", "rust-java-pods", "java", samples["java_v1"], 2),
        ]
        for name, slug, runtime, sample, replicas in deployments:
            resp = await client.post(
                "/api/services",
                data={
                    "name": name,
                    "slug": slug,
                    "runtime": runtime,
                    "health_path": sample["health_path"],
                    "replicas": str(replicas),
                    "lb_strategy": "round_robin",
                    "auto_start": "true",
                },
                files={"file": (sample["filename"], sample["code"].encode("utf-8"), "text/plain")},
            )
            assert resp.status_code == 201, f"Failed {slug}: {resp.text}"
            svc = resp.json()
            assert svc["running_pods"] == replicas and svc["healthy_pods"] == replicas
            ports = [p["port"] for p in svc["pods"]]
            assert len(set(ports)) == replicas, f"Pods must have isolated ports: {ports}"
            print(f"[PASS] Deployed {runtime.upper()} '{slug}' with {replicas} isolated Pods on ports {ports}")

        # 3. Verify Round-Robin Load Balancing across 3 Python Pods (9 requests -> 3 each)
        pod_hits = Counter()
        for _ in range(9):
            res = await client.get("/gateway/rust-py-pods/")
            assert res.status_code == 200
            assert res.headers.get("x-lb-strategy") == "round_robin"
            pod_hits[res.json()["pod"]] += 1
        assert len(pod_hits) == 3 and all(v == 3 for v in pod_hits.values()), f"Expected 3/3/3 RR, got {pod_hits}"
        print(f"[PASS] Round-Robin Load Balancer verified across 3 Pods: {dict(pod_hits)}")

        # 4. Switch to IP-Hash & verify sticky pod routing, then switch to Least-Connections
        b_resp = await client.put("/api/services/rust-py-pods/balancer", json={"strategy": "ip_hash"})
        assert b_resp.status_code == 200 and b_resp.json()["lb_strategy"] == "ip_hash"
        sticky_pods = {
            (await client.get("/gateway/rust-py-pods/", headers={"X-Forwarded-For": "10.0.0.42"})).json()["pod"]
            for _ in range(5)
        }
        assert len(sticky_pods) == 1, f"IP-Hash should stick to 1 pod, got {sticky_pods}"
        print(f"[PASS] IP-Hash Load Balancer verified (client 10.0.0.42 -> {sticky_pods})")

        b_lc = await client.put("/api/services/rust-py-pods/balancer", json={"strategy": "least_connections"})
        assert b_lc.status_code == 200 and b_lc.json()["lb_strategy"] == "least_connections"
        assert (await client.get("/gateway/rust-py-pods/")).headers.get("x-lb-strategy") == "least_connections"
        await client.put("/api/services/rust-py-pods/balancer", json={"strategy": "round_robin"})
        print("[PASS] Least-Connections strategy switched and verified")

        # 5. Verify Per-API Rate Limiting (burst=3, rps=0.5 on rust-node-pods, while rust-py-pods is unlimited)
        rl_resp = await client.put(
            "/api/services/rust-node-pods/rate-limit",
            json={"enabled": True, "rps": 0.5, "burst": 3, "key": "global"},
        )
        assert rl_resp.status_code == 200 and rl_resp.json()["rate_limit_enabled"] is True

        statuses = []
        for _ in range(6):
            r = await client.get("/gateway/rust-node-pods/")
            statuses.append(r.status_code)
        assert statuses[:3] == [200, 200, 200], f"First 3 burst should pass: {statuses}"
        assert statuses[3:] == [429, 429, 429], f"Excess requests should return 429: {statuses}"
        # Verify another API without rate limit is still 200 OK
        other_ok = await client.get("/gateway/rust-py-pods/")
        assert other_ok.status_code == 200
        print(f"[PASS] Per-API Rate Limit verified (burst=3 -> {statuses}; other API unaffected -> 200)")

        # Disable rate limit for clean state
        await client.put("/api/services/rust-node-pods/rate-limit", json={"enabled": False, "rps": 10.0, "burst": 20, "key": "global"})

        # 6. Live Pod Scaling (3 -> 4 -> 2)
        up = await client.post("/api/services/rust-py-pods/scale", json={"replicas": 4})
        assert up.status_code == 200 and up.json()["running_pods"] == 4
        down = await client.post("/api/services/rust-py-pods/scale", json={"replicas": 2})
        assert down.status_code == 200 and down.json()["running_pods"] == 2
        print("[PASS] Live Pod Scaling (3 -> 4 -> 2 Pods) verified!")

        # 7. Zero-Downtime Blue-Green N-Pod Hot-Swap (v1 -> v2 on 2 Pods under continuous traffic)
        py_v2 = samples["python_v2"]
        stop_load = False
        failures = []
        seen_versions = set()

        async def probe():
            while not stop_load:
                try:
                    resp = await client.get("/gateway/rust-py-pods/")
                    if resp.status_code != 200:
                        failures.append(resp.status_code)
                    else:
                        seen_versions.add(resp.json()["version"])
                except Exception as exc:  # noqa: BLE001
                    failures.append(str(exc))
                await asyncio.sleep(0.03)

        t = asyncio.create_task(probe())
        await asyncio.sleep(0.25)
        swap = await client.post(
            "/api/services/rust-py-pods/deploy",
            files={"file": (py_v2["filename"], py_v2["code"].encode("utf-8"), "text/plain")},
        )
        assert swap.status_code == 200, swap.text
        await asyncio.sleep(0.4)
        stop_load = True
        await t

        assert not failures, f"Hot-swap had failures: {failures}"
        assert seen_versions == {"1.0.0", "2.0.0-HOTSWAP"}, f"Expected v1 & v2, got {seen_versions}"
        print(f"[PASS] Zero-Downtime N-Pod Blue-Green Hot-Swap verified (0 errors, seen={sorted(seen_versions)})")

        # 8. Swagger UI & OpenAPI JSON
        assert (await client.get("/docs", follow_redirects=True)).status_code == 200
        oa = (await client.get("/openapi.json")).json()
        assert "/api/services/{id}/scale" in oa["paths"]
        assert "/api/services/{id}/balancer" in oa["paths"]
        assert "/api/services/{id}/rate-limit" in oa["paths"]
        print("[PASS] Rust Swagger UI (/docs) & OpenAPI (/openapi.json) verified!")
        print("\nALL RUST BACKEND2 VERIFICATION TESTS PASSED!")


if __name__ == "__main__":
    try:
        asyncio.run(main())
    except Exception as e:  # noqa: BLE001
        print(f"[FAIL] {e}", file=sys.stderr)
        sys.exit(1)
