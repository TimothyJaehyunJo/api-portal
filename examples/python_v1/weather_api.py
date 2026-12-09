import os
from datetime import datetime, timezone
from fastapi import FastAPI
from pydantic import BaseModel

app = FastAPI(title="Python Weather & Calculator API", version="1.0.0")


class CalcRequest(BaseModel):
    a: float
    b: float
    op: str = "add"


@app.get("/")
def root():
    return {
        "service": "python-api",
        "language": "Python (FastAPI)",
        "version": "1.0.0",
        "port": os.getenv("PORT"),
        "message": "안녕하세요! Python API v1 서비스가 정상 서빙 중입니다.",
        "endpoints": ["GET /", "GET /health", "GET /weather?city=Seoul", "POST /calculate"],
    }


@app.get("/health")
def health():
    return {"status": "UP", "version": "1.0.0", "timestamp": datetime.now(timezone.utc).isoformat()}


@app.get("/weather")
def get_weather(city: str = "Seoul"):
    forecasts = {
        "Seoul": {"temp_c": 18.5, "condition": "Sunny"},
        "Busan": {"temp_c": 21.0, "condition": "Breezy"},
        "Jeju": {"temp_c": 22.3, "condition": "Partly Cloudy"},
    }
    data = forecasts.get(city, {"temp_c": 19.0, "condition": "Clear"})
    return {"city": city, "version": "1.0.0", **data}


@app.post("/calculate")
def calculate(req: CalcRequest):
    ops = {
        "add": req.a + req.b,
        "sub": req.a - req.b,
        "mul": req.a * req.b,
        "div": req.a / req.b if req.b != 0 else None,
    }
    return {"version": "1.0.0", "operation": req.op, "result": ops.get(req.op)}
