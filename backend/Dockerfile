# Stage 1: Build Rust backend release binary
FROM rust:bookworm AS builder

WORKDIR /build
COPY backend/Cargo.toml backend/Cargo.lock ./
# Cache dependencies first
RUN mkdir -p src && echo "fn main() {}" > src/main.rs && cargo build --release && rm -rf src

COPY backend/src ./src
RUN touch src/main.rs && cargo build --release

# Stage 2: Runtime with Python, Node.js, OpenJDK, and FastAPI/Uvicorn for N-Pod execution
FROM debian:bookworm-slim

ENV DEBIAN_FRONTEND=noninteractive \
    PYTHONUNBUFFERED=1 \
    PORT=8800

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates curl python3 python3-pip python3-venv nodejs npm openjdk-17-jdk-headless procps \
    && rm -rf /var/lib/apt/lists/* \
    && ln -sf /usr/bin/python3 /usr/bin/python \
    && pip3 install --no-cache-dir --break-system-packages fastapi uvicorn[standard] pydantic httpx uv

WORKDIR /app

COPY --from=builder /build/target/release/polyserve-backend /app/polyserve-backend

# Pre-build Java Port Virtualization Agent JAR inside the container (ASM7 compatible with JDK 17+)
COPY data/hooks/java/src /tmp/java-agent-src
RUN sed -i 's/Opcodes\.ASM9/Opcodes.ASM7/g' /tmp/java-agent-src/agent/polyserve/agent/BindTransformer.java \
    && mkdir -p /app/data/hooks/java/classes/boot /app/data/hooks/java/classes/agent \
    && javac -encoding UTF-8 -d /app/data/hooks/java/classes/boot /tmp/java-agent-src/boot/polyserve/PortHook.java \
    && javac -encoding UTF-8 --add-exports=java.base/jdk.internal.org.objectweb.asm=ALL-UNNAMED \
       -cp /app/data/hooks/java/classes/boot -d /app/data/hooks/java/classes/agent \
       /tmp/java-agent-src/agent/polyserve/agent/PortAgent.java \
       /tmp/java-agent-src/agent/polyserve/agent/BindTransformer.java \
    && printf "Manifest-Version: 1.0\nPremain-Class: polyserve.agent.PortAgent\nCan-Retransform-Classes: true\nCan-Redefine-Classes: true\nAdd-Exports: java.base/jdk.internal.org.objectweb.asm\n" > /tmp/MANIFEST.MF \
    && jar cf /app/data/hooks/java/polyserve-port-hook-boot.jar -C /app/data/hooks/java/classes/boot . \
    && jar cfm /app/data/hooks/java/polyserve-port-agent.jar /tmp/MANIFEST.MF -C /app/data/hooks/java/classes/agent . \
    && rm -rf /tmp/java-agent-src /tmp/MANIFEST.MF /app/data/hooks/java/classes

RUN mkdir -p /app/data/pods /app/data/logs/pods /app/data/hooks/python /app/data/hooks/node

EXPOSE 8800

CMD ["/app/polyserve-backend"]
