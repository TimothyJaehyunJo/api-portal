import os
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
