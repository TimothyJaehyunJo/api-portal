use crate::models::SampleTemplateItem;

pub fn get_samples() -> Vec<SampleTemplateItem> {
    vec![
        SampleTemplateItem {
            key: "python_v1".to_string(),
            title: "Python Pod-Aware Weather API (v1)".to_string(),
            runtime: "python".to_string(),
            filename: "weather_api.py".to_string(),
            health_path: "/health".to_string(),
            description: "FastAPI 기반 멀티-Pod 격리 서빙 샘플 (응답에 POD_NAME, PORT 포함)".to_string(),
            version_tag: "v1.0.0".to_string(),
            code: r#"import os
from datetime import datetime, timezone
from fastapi import FastAPI
from pydantic import BaseModel

app = FastAPI(title="Python Pod-Aware API", version="1.0.0")


class CalcRequest(BaseModel):
    a: float
    b: float
    op: str = "add"


@app.get("/")
def root():
    return {
        "service": "python-pod-api",
        "language": "Python (FastAPI)",
        "version": "1.0.0",
        "pod": os.getenv("POD_NAME", "pod-0"),
        "pod_index": int(os.getenv("POD_INDEX", "0")),
        "port": os.getenv("PORT"),
        "message": "Rust backend2 N-Pod 격리 환경에서 서빙 중입니다!",
    }


@app.get("/health")
def health():
    return {
        "status": "UP",
        "version": "1.0.0",
        "pod": os.getenv("POD_NAME", "pod-0"),
        "timestamp": datetime.now(timezone.utc).isoformat(),
    }


@app.get("/weather")
def weather(city: str = "Seoul"):
    return {
        "city": city,
        "temp_c": 19.5,
        "served_by_pod": os.getenv("POD_NAME", "pod-0"),
        "port": os.getenv("PORT"),
        "version": "1.0.0",
    }


@app.post("/calculate")
def calculate(req: CalcRequest):
    ops = {"add": req.a + req.b, "sub": req.a - req.b, "mul": req.a * req.b}
    return {"version": "1.0.0", "pod": os.getenv("POD_NAME", "pod-0"), "result": ops.get(req.op)}
"#
            .to_string(),
        },
        SampleTemplateItem {
            key: "python_v2".to_string(),
            title: "Python Pod-Aware Weather API (v2 무중단 교체)".to_string(),
            runtime: "python".to_string(),
            filename: "weather_api.py".to_string(),
            health_path: "/health".to_string(),
            description: "무중단 Blue-Green Pod 교체 테스트용 v2 소스코드".to_string(),
            version_tag: "v2.0.0-HOTSWAP".to_string(),
            code: r#"import os
from datetime import datetime, timezone
from fastapi import FastAPI
from pydantic import BaseModel

app = FastAPI(title="Python Pod-Aware API", version="2.0.0")


class CalcRequest(BaseModel):
    a: float
    b: float
    op: str = "add"


@app.get("/")
def root():
    return {
        "service": "python-pod-api",
        "language": "Python (FastAPI)",
        "version": "2.0.0-HOTSWAP",
        "pod": os.getenv("POD_NAME", "pod-0"),
        "pod_index": int(os.getenv("POD_INDEX", "0")),
        "port": os.getenv("PORT"),
        "message": "무중단 Pod 교체 완료! v2로 서빙 중입니다.",
    }


@app.get("/health")
def health():
    return {"status": "UP", "version": "2.0.0-HOTSWAP", "pod": os.getenv("POD_NAME", "pod-0"), "timestamp": datetime.now(timezone.utc).isoformat()}


@app.post("/calculate")
def calculate(req: CalcRequest):
    ops = {"add": req.a + req.b, "sub": req.a - req.b, "mul": req.a * req.b, "pow": req.a ** req.b}
    return {"version": "2.0.0-HOTSWAP", "pod": os.getenv("POD_NAME", "pod-0"), "result": ops.get(req.op)}
"#
            .to_string(),
        },
        SampleTemplateItem {
            key: "nodejs_v1".to_string(),
            title: "Node.js Pod-Aware Order API (v1)".to_string(),
            runtime: "nodejs".to_string(),
            filename: "order_server.js".to_string(),
            health_path: "/health".to_string(),
            description: "Node.js 멀티-Pod 부하분산 확인용 주문 API 샘플".to_string(),
            version_tag: "v1.0.0".to_string(),
            code: r#"const http = require("node:http");
const PORT = Number(process.env.PORT || 3000);
const POD = process.env.POD_NAME || "pod-0";

const server = http.createServer((req, res) => {
  res.writeHead(200, { "Content-Type": "application/json; charset=utf-8" });
  if (req.url === "/health") {
    res.end(JSON.stringify({ status: "UP", version: "1.0.0", pod: POD, port: PORT }));
    return;
  }
  res.end(JSON.stringify({
    service: "nodejs-pod-order",
    version: "1.0.0",
    pod: POD,
    pod_index: Number(process.env.POD_INDEX || 0),
    port: PORT,
    path: req.url,
  }));
});

server.listen(PORT, "127.0.0.1", () => console.log(`[${POD}] Node.js listening on ${PORT}`));
"#
            .to_string(),
        },
        SampleTemplateItem {
            key: "java_v1".to_string(),
            title: "Java Pod-Aware Inventory API (v1)".to_string(),
            runtime: "java".to_string(),
            filename: "InventoryApi.java".to_string(),
            health_path: "/health".to_string(),
            description: "Java OpenJDK 21 멀티-Pod 격리 서빙 샘플".to_string(),
            version_tag: "v1.0.0".to_string(),
            code: r#"import com.sun.net.httpserver.HttpServer;
import java.io.OutputStream;
import java.net.InetSocketAddress;
import java.nio.charset.StandardCharsets;

public class InventoryApi {
    public static void main(String[] args) throws Exception {
        int port = Integer.parseInt(System.getenv().getOrDefault("PORT", "8080"));
        String pod = System.getenv().getOrDefault("POD_NAME", "pod-0");
        HttpServer server = HttpServer.create(new InetSocketAddress("127.0.0.1", port), 0);
        server.createContext("/", ex -> {
            String path = ex.getRequestURI().getPath();
            String json = "/health".equals(path)
                ? String.format("{\"status\":\"UP\",\"version\":\"1.0.0\",\"pod\":\"%s\"}", pod)
                : String.format("{\"service\":\"java-pod-inventory\",\"version\":\"1.0.0\",\"pod\":\"%s\",\"port\":%d}", pod, port);
            byte[] b = json.getBytes(StandardCharsets.UTF_8);
            ex.getResponseHeaders().set("Content-Type", "application/json; charset=utf-8");
            ex.sendResponseHeaders(200, b.length);
            try (OutputStream os = ex.getResponseBody()) { os.write(b); }
        });
        server.start();
        System.out.println("[" + pod + "] Java InventoryApi listening on " + port);
    }
}
"#
            .to_string(),
        },
    ]
}
