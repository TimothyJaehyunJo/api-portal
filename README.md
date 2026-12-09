# PolyServe API Portal (Rust Backend + React Dashboard + PostgreSQL 16)

Python, Node.js, Java 소스코드를 업로드하여 **N개의 격리 Pod**로 실행하고, **내장 L7 로드밸런서**와 **API별 Rate Limiter**로 트래픽을 제어하며, **무중단(Blue-Green) 교체** 및 **실시간 Health 모니터링**을 제공하는 API 포탈입니다. Docker Compose, 독립 Linux 서버, Kubernetes(K8s) 환경 배포를 모두 지원합니다.

---

## 아키텍처 및 기술 스택

| 구성 요소 | 기술 스택 | 역할 |
| --- | --- | --- |
| **Backend (`backend/`)** | **Rust** (Axum 0.8, Tokio, SQLx, Reqwest, DashMap, utoipa) | 멀티 런타임(Python/Node.js/Java) Pod 빌드·격리 실행, L7 로드밸런서(`round_robin`, `least_connections`, `random`, `ip_hash`), Token Bucket Rate Limiter(`HTTP 429`), Blue-Green 무중단 교체, Swagger UI(`/docs`) |
| **Frontend (`frontend/`)** | **React 19** + Vite 6 + Tailwind CSS 4 + Recharts 2 + Nginx | 실시간 Health 대시보드, N-Pod 스케일링, 로드밸런서 전략 전환, Rate Limit 정책 설정, API 호출 테스터 |
| **Registry (로컬 Windows PC)** | **PostgreSQL 16 (`postgresql-x64-16`)** | `services`, `deployments`, `pods`, `health_logs` 영속 관리 |
| **Installers (`resources/`)** | Windows / Linux 설치 파일 및 자동 설치 스크립트 | 오프라인/수동 서버 구성을 위한 런타임 설치 파일 및 `install-backend.sh`, `install-frontend.sh` 제공 |

---

## 게이트웨이 슬러그(Slug) 및 라우팅 동작

**게이트웨이 슬러그(`slug`)**는 업로드된 각 API 서비스를 게이트웨이 URL 경로에서 식별하기 위한 **고유한 URL 친화적 라우팅 키**입니다.

- **생성 규칙**: 서비스 생성(`POST /api/services`) 시 `slug`를 직접 지정하지 않으면 [pod_manager.rs](backend/src/pod_manager.rs)의 `PodManager::slugify`가 서비스 이름을 소문자·영숫자·하이픈(`-`, `_`) 형태로 자동 변환하며, 중복 시 `-2` 등의 접미사가 붙습니다.
- **호출 URL 형식**:
  - Frontend 프록시 경유: `http://localhost:8888/gateway/{slug}/...`
  - Backend 직접 호출: `http://localhost:8800/gateway/{slug}/...`
- **요청 처리 흐름** ([routes.rs](backend/src/routes.rs) `gateway_root` / `gateway_subpath` → `proxy_gateway`):
  1. `state.pm.lb.get(&slug)`로 해당 `slug`에 매핑된 Pod 풀 조회 (미등록·중지 시 `503`)
  2. `state.pm.rl.check_and_consume(...)`로 서비스별 Rate Limit 검사 (초과 시 `429`)
  3. `pool.select_pod(&client_ip)`로 로드밸런서 전략에 따라 정상 Pod 선택 후 `http://127.0.0.1:{pod.port}/{subpath}`로 프록시 전달 (응답 헤더 `X-Portal-Service: {slug}` 포함)

---

## PostgreSQL 접속 정보 및 설정 위치

### 접속 정보 (로컬 Windows PC)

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

> `C:\Program Files\PostgreSQL\16\data\pg_hba.conf`에 WSL/Docker 대역(`172.16.0.0/12`, `scram-sha-256`) 접속이 허용되어 있습니다.

### 접속 정보 설정 위치

- **Docker Compose 실행 시**: [docker-compose.yml](docker-compose.yml)의 `services.backend.environment.DATABASE_URL` 및 `extra_hosts`
- **직접 실행 시 (Linux / 로컬)**: 환경변수 `DATABASE_URL` (참고: [.env.example](.env.example), 미설정 시 [config.rs](backend/src/config.rs) 기본 동작에 따라 내장 PostgreSQL 모드로 동작)

---

## 1. Docker Compose 실행 방법 (WSL / Docker)

Backend와 Frontend는 Docker Compose로 실행되며, PostgreSQL은 로컬 Windows PC에 설치된 인스턴스를 사용합니다.

```bash
docker compose build
docker compose up -d
```

- **React Health 대시보드**: http://localhost:8888
- **Rust Backend API & Swagger UI**: http://localhost:8800/docs

재부팅 등으로 WSL 호스트 IP가 변경된 경우 아래 명령으로 호스트 IP를 갱신해 실행합니다.

```bash
WINDOWS_HOST_IP=$(ip route show default | awk '{print $3}') docker compose up -d
```

---

## 2. Linux 서버 수동 설치 매뉴얼 (Backend / Frontend 분리)

Docker를 사용하지 않고 **별도의 Linux 서버(Ubuntu/Debian x86_64 기준)**에 Backend와 Frontend를 각각 수동으로 설치·기동하는 절차입니다. [resources/linux](resources/linux)에 포함된 설치 파일과 전용 스크립트를 사용합니다.

### 2-1. 사전 준비 (DB 원격 접속 허용)

로컬 PC(또는 별도 DB 서버)의 PostgreSQL 16에 Backend 서버가 접속할 수 있도록 설정합니다.

1. `postgresql.conf`에서 `listen_addresses = '*'`, `port = 5433` 확인
2. `pg_hba.conf`에 Backend 서버 IP 대역 허용 추가 후 리로드:
   ```text
   host    all             all             <BACKEND_SERVER_IP>/32    scram-sha-256
   ```
   ```powershell
   $env:PGPASSWORD="postgres"
   & "C:\Program Files\PostgreSQL\16\bin\psql.exe" -h 127.0.0.1 -p 5433 -U postgres -c "SELECT pg_reload_conf();"
   ```
3. Windows 방화벽에서 TCP `5433` 인바운드 허용

---

### 2-2. Backend Linux 서버 수동 설치

1. **런타임 일괄 설치** (OpenJDK 17, Node.js 22, `uv`, Rust/Cargo, Python 3.12 + `fastapi`/`uvicorn`/`pydantic`/`httpx`)
   ```bash
   cd /opt/api-portal/resources/linux
   chmod +x install-backend.sh
   sudo bash install-backend.sh
   source /etc/profile.d/polyserve-backend-env.sh
   ```

2. **Backend 바이너리 및 Java Port Agent JAR 빌드**
   ```bash
   cd /opt/api-portal

   # 1) Rust 릴리즈 바이너리 빌드
   cd backend
   cargo build --release
   cd ..
   # 산출물: backend/target/release/polyserve-backend

   # 2) Java Port Virtualization Agent JAR 빌드
   mkdir -p /tmp/java-agent/classes/boot /tmp/java-agent/classes/agent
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

   jar cf data/hooks/java/polyserve-port-hook-boot.jar -C /tmp/java-agent/classes/boot .
   jar cfm data/hooks/java/polyserve-port-agent.jar /tmp/java-agent/MANIFEST.MF -C /tmp/java-agent/classes/agent .
   rm -rf /tmp/java-agent
   ```

3. **systemd 서비스 등록 및 기동** (`/etc/systemd/system/polyserve-backend.service`)
   > `polyserve-backend`는 작업 디렉터리(`WorkingDirectory`) 기준 `data/pods`, `data/logs`, `data/hooks`를 사용하므로 프로젝트 루트로 지정해야 합니다.

   ```ini
   [Unit]
   Description=PolyServe API Portal Backend
   After=network.target

   [Service]
   Type=simple
   WorkingDirectory=/opt/api-portal
   Environment="PORT=8800"
   Environment="PYTHONUNBUFFERED=1"
   Environment="PATH=/opt/python/3.12.10/bin:/opt/node/current/bin:/opt/java/jdk-17/bin:/opt/rust/cargo/bin:/usr/local/bin:/usr/bin:/bin"
   Environment="DATABASE_URL=postgresql://postgres:postgres@<DB_HOST_IP>:5433/api_portal_v2"
   ExecStart=/opt/api-portal/backend/target/release/polyserve-backend
   Restart=always
   RestartSec=3

   [Install]
   WantedBy=multi-user.target
   ```

   ```bash
   sudo systemctl daemon-reload
   sudo systemctl enable --now polyserve-backend
   sudo systemctl status polyserve-backend
   curl -fsS http://127.0.0.1:8800/api/health/overview
   ```

---

### 2-3. Frontend Linux 서버 수동 설치

1. **Node.js 22 및 Nginx 일괄 설치**
   ```bash
   cd /opt/api-portal/resources/linux
   chmod +x install-frontend.sh
   sudo bash install-frontend.sh
   source /etc/profile.d/polyserve-frontend-env.sh
   ```

2. **정적 파일 빌드 및 웹 루트 배포**
   ```bash
   cd /opt/api-portal/frontend
   npm ci --no-audit --no-fund
   npm run build

   sudo rm -rf /usr/share/nginx/html/*
   sudo cp -r dist/* /usr/share/nginx/html/
   ```

3. **Nginx 리버스 프록시 설정 및 기동**
   - [frontend/nginx.conf](frontend/nginx.conf)의 `http://backend:8800`을 실제 Backend 서버 주소(`http://<BACKEND_SERVER_IP>:8800`)로 변경해 적용합니다.
   ```bash
   sudo cp /opt/api-portal/frontend/nginx.conf /etc/nginx/conf.d/polyserve.conf
   sudo sed -i 's|http://backend:8800|http://<BACKEND_SERVER_IP>:8800|g' /etc/nginx/conf.d/polyserve.conf
   sudo rm -f /etc/nginx/sites-enabled/default

   sudo nginx -t
   sudo systemctl enable --now nginx
   sudo systemctl reload nginx
   ```
   - 브라우저 접속 확인: `http://<FRONTEND_SERVER_IP>`

---

## 3. Kubernetes(K8s) 수동 설치 매뉴얼 (Docker 미사용, Pod 개별 배포)

Docker 이미지를 빌드하거나 `docker compose`를 사용하지 않고, **로컬에서 빌드한 산출물을 Kubernetes의 `backend` Pod와 `frontend` Pod에 각각 수동으로 설치·기동**하는 절차입니다.

### 3-1. 아키텍처 개요

- **PostgreSQL 16 (외부 DB)**: 로컬 Windows PC에서 실행 (`<PC_IP>:5433`, DB: `api_portal_v2`)
- **Backend Pod (`backend`)**: `debian:bookworm-slim` 베이스 컨테이너에 Rust 바이너리(`polyserve-backend`)와 멀티 런타임(Python/Node/Java)을 수동 설치 (`8800` 포트)
- **Frontend Pod (`frontend`)**: `nginx:alpine` 베이스 컨테이너에 정적 빌드 파일(`frontend/dist`)과 [nginx.conf](frontend/nginx.conf)를 배치 (`80` 포트 → NodePort/LoadBalancer 노출)
- **Service 이름 규약**: `frontend/nginx.conf`가 `http://backend:8800`으로 프록시하므로, K8s Backend Service 이름을 반드시 `backend`로 생성합니다.

### 3-2. 사전 준비 (네트워크 & Secret 생성)

1. **로컬 PostgreSQL에 K8s Pod/노드 대역 허용** (`pg_hba.conf` + 방화벽 `5433` 허용)
   ```text
   host    all             all             10.244.0.0/16           scram-sha-256
   host    all             all             192.168.0.0/16          scram-sha-256
   ```
2. **네임스페이스 및 DB 접속 Secret 생성**
   ```bash
   kubectl create namespace api-portal

   kubectl create secret generic postgres-secret \
     -n api-portal \
     --from-literal=DATABASE_URL="postgresql://postgres:postgres@<LOCAL_PC_IP>:5433/api_portal_v2"
   ```

### 3-3. 산출물 빌드 (Linux 타깃)

- **Backend & Java Agent JAR**: [2-2절 2단계](#2-2-backend-linux-서버-수동-설치)와 동일하게 Linux 환경(또는 WSL Ubuntu)에서 `cargo build --release` 및 Java Agent JAR 빌드 수행
- **Frontend**: `cd frontend && npm ci --no-audit --no-fund && npm run build`

### 3-4. Backend Pod 및 Service 수동 설치 (`k8s-backend.yaml`)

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

# 런타임 설치
kubectl exec -n api-portal backend -- bash -c "
  mkdir -p /app/data/pods /app/data/logs/pods /app/data/hooks/java /app/data/hooks/python /app/data/hooks/node && \
  apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates curl python3 python3-pip python3-venv nodejs npm openjdk-17-jdk-headless procps && \
  rm -rf /var/lib/apt/lists/* && \
  ln -sf /usr/bin/python3 /usr/bin/python && \
  pip3 install --no-cache-dir --break-system-packages fastapi uvicorn[standard] pydantic httpx uv
"

# 바이너리 및 Java Agent JAR 복사 후 기동
kubectl cp backend/target/release/polyserve-backend api-portal/backend:/app/polyserve-backend
kubectl cp data/hooks/java/polyserve-port-hook-boot.jar api-portal/backend:/app/data/hooks/java/polyserve-port-hook-boot.jar
kubectl cp data/hooks/java/polyserve-port-agent.jar api-portal/backend:/app/data/hooks/java/polyserve-port-agent.jar
kubectl exec -n api-portal backend -- chmod +x /app/polyserve-backend
kubectl exec -n api-portal backend -- bash -c "nohup /app/polyserve-backend > /app/data/logs/backend.log 2>&1 &"
kubectl exec -n api-portal backend -- curl -fsS http://127.0.0.1:8800/api/health/overview
```

> **참고**: 재기동 시 자동 실행되도록 하려면 설치 완료 후 Pod의 `command`를 `["/app/polyserve-backend"]`로 변경하고 `readinessProbe`(`httpGet: /api/health/overview:8800`)를 추가해 Deployment로 전환하는 것을 권장합니다.

### 3-5. Frontend Pod 및 Service 수동 설치 (`k8s-frontend.yaml`)

```bash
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

kubectl exec -n api-portal frontend -- rm -rf /usr/share/nginx/html/*
kubectl cp frontend/dist/. api-portal/frontend:/usr/share/nginx/html/
kubectl exec -n api-portal frontend -- nginx -t
kubectl exec -n api-portal frontend -- nginx -s reload
```

### 3-6. K8s 배포 검증 및 트러블슈팅

- **접속 확인**: `http://<K8S_NODE_IP>:30080` 또는 포트 포워딩:
  ```bash
  kubectl port-forward -n api-portal svc/frontend 8888:80
  kubectl port-forward -n api-portal svc/backend 8800:8800
  ```
- **DB 연결 실패 시**: `kubectl exec -n api-portal backend -- curl -v telnet://<LOCAL_PC_IP>:5433`로 TCP 도달 여부, Windows 방화벽 `5433` 및 `pg_hba.conf` 확인
- **Frontend `/api/` 호출 `502 Bad Gateway` 시**: `kubectl get svc -n api-portal`에서 Backend Service 이름이 `backend`인지, `8800` 포트가 리슨 중인지 확인
- **`Exec format error` 발생 시**: Windows `.exe`가 아닌 Linux 타깃(`x86_64-unknown-linux-gnu`)으로 빌드했는지 확인

---

## 검증 및 부하 테스트

- **E2E 통합 검증**:
  ```bash
  python backend/verify_e2e.py
  ```
- **부하 테스트 바이너리 실행** ([stress_test.rs](backend/src/bin/stress_test.rs)):
  ```bash
  cd backend
  cargo run --release --bin stress_test
  ```
