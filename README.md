# PolyServe API Portal (Rust Backend + React Dashboard + PostgreSQL 16)

Python, Node.js, Java 소스코드를 업로드하여 **N개의 격리 Pod**로 실행하고, **내장 L7 로드밸런서**와 **API별 Rate Limiter**로 트래픽을 제어하며, **무중단(Blue-Green) 교체** 및 **실시간 Health 모니터링**을 제공하는 Docker 기반 API 포탈입니다.

## 아키텍처 및 기술 스택

| 구성 요소 | 기술 스택 | 역할 |
| --- | --- | --- |
| **Backend (`backend/`)** | **Rust** (Axum 0.8, Tokio, SQLx, Reqwest, DashMap, utoipa) | 멀티 런타임 Pod 빌드·격리 실행, L7 로드밸런서(`round_robin`, `least_connections`, `random`, `ip_hash`), Token Bucket Rate Limiter(`HTTP 429`), Blue-Green 무중단 교체, Swagger UI(`/docs`) |
| **Frontend (`frontend/`)** | **React 19** + Vite + Tailwind CSS + Recharts + Nginx | 실시간 Health 대시보드, N-Pod 스케일링, 로드밸런서 전략 전환, Rate Limit 정책 설정, API 호출 테스터 |
| **Registry (로컬 Windows PC)** | **PostgreSQL 16 (`postgresql-x64-16`)** | `services`, `deployments`, `pods`, `health_logs` 영속 관리 |

## 실행 방법 (WSL / Docker Compose)

Backend와 Frontend는 Docker Compose로 실행되며, PostgreSQL은 로컬 Windows PC에 설치된 인스턴스를 사용합니다.

```bash
docker compose build
docker compose up -d
```

- **React Health 대시보드**: http://localhost:5173
- **Rust Backend API & Swagger UI**: http://localhost:8800/docs

### 재부팅 등으로 WSL 호스트 IP가 변경된 경우

```bash
WINDOWS_HOST_IP=$(ip route show default | awk '{print $3}') docker compose up -d
```

## PostgreSQL 접속 정보 (로컬 Windows PC)

| 항목 | 값 |
| --- | --- |
| **Windows 서비스** | `postgresql-x64-16` (`C:\Program Files\PostgreSQL\16\data`) |
| **Host (로컬 PC)** | `127.0.0.1` (`localhost`) |
| **Host (Docker Backend)** | `host.docker.internal` (`extra_hosts` → `WINDOWS_HOST_IP`, 기본 `172.22.208.1`) |
| **Port** | `5433` |
| **Database** | `api_portal_v2` |
| **접속 아이디 (User)** | `postgres` |
| **패스워드 (Password)** | `postgres` |
| **로컬 접속 URI** | `postgresql://postgres:postgres@localhost:5433/api_portal_v2` |
| **컨테이너 접속 URI** | `postgresql://postgres:postgres@host.docker.internal:5433/api_portal_v2` |

> `pg_hba.conf`에 WSL/Docker 대역(`172.16.0.0/12`, `scram-sha-256`) 접속이 허용되어 있습니다.

## 리포트 및 검증

- **5,000 VU 스트레스 테스트 리포트**: `stress_test_report.html` (`backend/src/bin/stress_test.rs`)
- **Rust vs Python 백엔드 비교 리포트**: `backend_comparison_report.html`
- **E2E 통합 검증**: `python backend/verify_e2e.py`

---

## Kubernetes(K8s) 수동 설치 매뉴얼 (Docker 미사용, Pod 개별 배포)

Docker 이미지를 빌드하거나 `docker compose`를 사용하지 않고, **로컬에서 빌드한 산출물을 Kubernetes의 `backend` Pod와 `frontend` Pod에 각각 수동으로 설치·기동**하는 절차입니다.

### 1. 아키텍처 개요

- **PostgreSQL 16 (외부 DB)**: 로컬 Windows PC에서 실행 (`<PC_IP>:5433`, DB: `api_portal_v2`)
- **Backend Pod (`backend`)**: `debian:bookworm-slim` 베이스 컨테이너에 Rust 바이너리(`polyserve-backend`)와 멀티 런타임(Python/Node/Java)을 수동 설치 (`8800` 포트)
- **Frontend Pod (`frontend`)**: `nginx:alpine` 베이스 컨테이너에 정적 빌드 파일(`frontend/dist`)과 [nginx.conf](frontend/nginx.conf)를 배치 (`80` 포트 → NodePort/LoadBalancer 노출)
- **Service 이름 규약**: `frontend/nginx.conf`가 `http://backend:8800`으로 프록시하므로, K8s Backend Service 이름을 반드시 `backend`로 생성합니다.

---

### 2. 사전 준비 (네트워크 & 로컬 PostgreSQL 설정)

1. **로컬 PC IP 확인** (K8s 워커 노드에서 접근 가능한 IP 확인)
   ```powershell
   ipconfig
   ```
   > 예: `192.168.0.10` (단일 PC 내 Minikube/kind/Docker Desktop K8s가 아닌 외부/WSL 기반 클러스터라면 K8s 노드와 통신 가능한 LAN IP 또는 WSL 호스트 IP를 사용)

2. **로컬 PostgreSQL 원격 접속 허용**
   - `C:\Program Files\PostgreSQL\16\data\postgresql.conf` 확인:
     ```ini
     listen_addresses = '*'
     port = 5433
     ```
   - `C:\Program Files\PostgreSQL\16\data\pg_hba.conf`에 K8s Pod CIDR(예: `10.244.0.0/16`) 및 노드 대역 추가 후 설정 리로드:
     ```text
     host    all             all             10.244.0.0/16           scram-sha-256
     host    all             all             192.168.0.0/16          scram-sha-256
     ```
     ```powershell
     $env:PGPASSWORD="postgres"
     & "C:\Program Files\PostgreSQL\16\bin\psql.exe" -h 127.0.0.1 -p 5433 -U postgres -c "SELECT pg_reload_conf();"
     ```
   - **Windows 방화벽**: TCP `5433` 인바운드 규칙 허용

3. **네임스페이스 및 DB 접속 Secret 생성**
   ```bash
   kubectl create namespace api-portal

   kubectl create secret generic postgres-secret \
     -n api-portal \
     --from-literal=DATABASE_URL="postgresql://postgres:postgres@<LOCAL_PC_IP>:5433/api_portal_v2"
   ```

---

### 3. 로컬에서 산출물 빌드 (Docker 없이 직접 빌드)

1. **Backend 바이너리 및 Java Agent JAR 빌드** (Linux x86_64/arm64 타깃 — K8s 노드 아키텍처와 일치해야 함)
   ```bash
   # Rust 릴리즈 바이너리 빌드
   cd backend
   cargo build --release
   # 산출물: backend/target/release/polyserve-backend

   # Java Port Virtualization Agent JAR 빌드 (JDK 17+ 필요)
   cd ..
   mkdir -p /tmp/java-agent/classes/boot /tmp/java-agent/classes/agent /tmp/java-agent/out
   cp -r data/hooks/java/src /tmp/java-agent/src
   sed -i 's/Opcodes\.ASM9/Opcodes.ASM7/g' /tmp/java-agent/src/agent/polyserve/agent/BindTransformer.java

   javac -encoding UTF-8 -d /tmp/java-agent/classes/boot /tmp/java-agent/src/boot/polyserve/PortHook.java
   javac -encoding UTF-8 --add-exports=java.base/jdk.internal.org.objectweb.asm=ALL-UNNAMED \
     -cp /tmp/java-agent/classes/boot -d /tmp/java-agent/classes/agent \
     /tmp/java-agent/src/agent/polyserve/agent/PortAgent.java \
     /tmp/java-agent/src/agent/polyserve/agent/BindTransformer.java

   cat << 'EOF' > /tmp/java-agent/MANIFEST.MF
   Manifest-Version: 1.0
   Premain-Class: polyserve.agent.PortAgent
   Can-Retransform-Classes: true
   Can-Redefine-Classes: true
   Add-Exports: java.base/jdk.internal.org.objectweb.asm
   EOF

   jar cf /tmp/java-agent/out/polyserve-port-hook-boot.jar -C /tmp/java-agent/classes/boot .
   jar cfm /tmp/java-agent/out/polyserve-port-agent.jar /tmp/java-agent/MANIFEST.MF -C /tmp/java-agent/classes/agent .
   ```

2. **Frontend 정적 파일 빌드**
   ```bash
   cd frontend
   npm ci --no-audit --no-fund
   npm run build
   # 산출물: frontend/dist/
   ```

---

### 4. Backend Pod 및 Service 수동 설치

#### 4-1. PVC, Pod, Service 매니페스트 적용 (`k8s-backend.yaml`)

```yaml
apiVersion: v1
kind: PersistentVolumeClaim
metadata:
  name: backend-pods-pvc
  namespace: api-portal
spec:
  accessModes: ["ReadWriteOnce"]
  resources:
    requests:
      storage: 2Gi
---
apiVersion: v1
kind: PersistentVolumeClaim
metadata:
  name: backend-logs-pvc
  namespace: api-portal
spec:
  accessModes: ["ReadWriteOnce"]
  resources:
    requests:
      storage: 1Gi
---
apiVersion: v1
kind: Pod
metadata:
  name: backend
  namespace: api-portal
  labels:
    app: backend
spec:
  containers:
    - name: backend
      image: debian:bookworm-slim
      # 수동 설치를 위해 대기 상태로 먼저 기동한 뒤 바이너리/패키지 설치
      command: ["/bin/sh", "-c", "sleep infinity"]
      workingDir: /app
      ports:
        - containerPort: 8800
      env:
        - name: PORT
          value: "8800"
        - name: PYTHONUNBUFFERED
          value: "1"
        - name: DATABASE_URL
          valueFrom:
            secretKeyRef:
              name: postgres-secret
              key: DATABASE_URL
      volumeMounts:
        - name: pods-vol
          mountPath: /app/data/pods
        - name: logs-vol
          mountPath: /app/data/logs
  volumes:
    - name: pods-vol
      persistentVolumeClaim:
        claimName: backend-pods-pvc
    - name: logs-vol
      persistentVolumeClaim:
        claimName: backend-logs-pvc
---
apiVersion: v1
kind: Service
metadata:
  name: backend
  namespace: api-portal
spec:
  selector:
    app: backend
  ports:
    - name: http
      port: 8800
      targetPort: 8800
```

```bash
kubectl apply -f k8s-backend.yaml
kubectl wait --for=condition=Ready pod/backend -n api-portal --timeout=120s
```

#### 4-2. Backend Pod 내부에 런타임 및 바이너리 수동 설치

```bash
# 1) 디렉터리 생성 및 런타임(Python, Node.js, JDK 17) 설치
kubectl exec -n api-portal backend -- bash -c "
  mkdir -p /app/data/pods /app/data/logs/pods /app/data/hooks/java /app/data/hooks/python /app/data/hooks/node && \
  apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates curl python3 python3-pip python3-venv nodejs npm openjdk-17-jdk-headless procps && \
  rm -rf /var/lib/apt/lists/* && \
  ln -sf /usr/bin/python3 /usr/bin/python && \
  pip3 install --no-cache-dir --break-system-packages fastapi uvicorn[standard] pydantic httpx uv
"

# 2) 빌드한 바이너리 및 Java Agent JAR 복사
kubectl cp backend/target/release/polyserve-backend api-portal/backend:/app/polyserve-backend
kubectl cp /tmp/java-agent/out/polyserve-port-hook-boot.jar api-portal/backend:/app/data/hooks/java/polyserve-port-hook-boot.jar
kubectl cp /tmp/java-agent/out/polyserve-port-agent.jar api-portal/backend:/app/data/hooks/java/polyserve-port-agent.jar
kubectl exec -n api-portal backend -- chmod +x /app/polyserve-backend

# 3) Backend 프로세스 기동 (백그라운드 실행 및 로그 확인)
kubectl exec -n api-portal backend -- bash -c "nohup /app/polyserve-backend > /app/data/logs/backend.log 2>&1 &"
kubectl exec -n api-portal backend -- curl -fsS http://127.0.0.1:8800/api/health/overview
```

> **참고**: 재기동 시 자동 실행되도록 하려면 설치 완료 후 Pod의 `command`를 `["/app/polyserve-backend"]`로 변경하고 `readinessProbe`(`httpGet: /api/health/overview:8800`)를 추가해 재생성(또는 Deployment 전환)하는 것을 권장합니다.

---

### 5. Frontend Pod 및 Service 수동 설치

#### 5-1. Nginx ConfigMap, Pod, Service 적용 (`k8s-frontend.yaml`)

```bash
# 기존 frontend/nginx.conf를 ConfigMap으로 등록
kubectl create configmap frontend-nginx-conf \
  -n api-portal \
  --from-file=default.conf=frontend/nginx.conf
```

```yaml
apiVersion: v1
kind: Pod
metadata:
  name: frontend
  namespace: api-portal
  labels:
    app: frontend
spec:
  containers:
    - name: frontend
      image: nginx:alpine
      ports:
        - containerPort: 80
      volumeMounts:
        - name: nginx-conf
          mountPath: /etc/nginx/conf.d/default.conf
          subPath: default.conf
  volumes:
    - name: nginx-conf
      configMap:
        name: frontend-nginx-conf
---
apiVersion: v1
kind: Service
metadata:
  name: frontend
  namespace: api-portal
spec:
  type: NodePort
  selector:
    app: frontend
  ports:
    - name: http
      port: 80
      targetPort: 80
      nodePort: 30080
```

```bash
kubectl apply -f k8s-frontend.yaml
kubectl wait --for=condition=Ready pod/frontend -n api-portal --timeout=120s
```

#### 5-2. Frontend 정적 파일 복사 및 Nginx 반영

```bash
# 로컬에서 빌드한 frontend/dist 내용을 Pod 내부 Nginx 웹 루트로 복사
kubectl exec -n api-portal frontend -- rm -rf /usr/share/nginx/html/*
kubectl cp frontend/dist/. api-portal/frontend:/usr/share/nginx/html/

# Nginx 설정 검증 및 리로드
kubectl exec -n api-portal frontend -- nginx -t
kubectl exec -n api-portal frontend -- nginx -s reload
```

---

### 6. 배포 검증 및 트러블슈팅

1. **Pod 및 Service 상태 확인**
   ```bash
   kubectl get pods,svc -n api-portal
   ```

2. **접속 테스트**
   - **NodePort 직접 접속**: `http://<K8S_NODE_IP>:30080`
   - **로컬 포트 포워딩**:
     ```bash
     kubectl port-forward -n api-portal svc/frontend 5173:80
     kubectl port-forward -n api-portal svc/backend 8800:8800
     ```
     - 대시보드: `http://localhost:5173`
     - Swagger UI: `http://localhost:8800/docs`
     - Health & DB 연결 확인: `http://localhost:8800/api/health/overview` (`"connected": true`, `"version": "PostgreSQL 16.16"` 확인)

3. **자주 발생하는 문제 점검**
   - **Backend가 PostgreSQL에 연결되지 않을 때**:
     - `kubectl exec -n api-portal backend -- curl -v telnet://<LOCAL_PC_IP>:5433`로 TCP 도달 여부 확인
     - Windows 방화벽 인바운드 `5433` 허용 여부 및 `pg_hba.conf`의 K8s Pod CIDR 허용 여부 확인
   - **Frontend에서 `/api/` 호출이 `502 Bad Gateway`일 때**:
     - Backend Service 이름이 `backend`인지(`kubectl get svc -n api-portal`)와 Backend Pod 내부 `8800` 포트 리슨 상태(`ps aux | grep polyserve-backend`) 확인
   - **로컬에서 빌드한 바이너리가 Pod에서 `Exec format error`가 날 때**:
     - Windows에서 직접 빌드한 `.exe`가 아닌 Linux 타깃(`x86_64-unknown-linux-gnu` 또는 WSL Ubuntu 내 `cargo build --release`)으로 빌드했는지 확인
