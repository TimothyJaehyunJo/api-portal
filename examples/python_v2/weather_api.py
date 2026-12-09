import os
from datetime import datetime, timezone
from fastapi import FastAPI
from pydantic import BaseModel

app = FastAPI(title="Python Weather & Calculator API", version="2.0.0")


class CalcRequest(BaseModel):
    a: float
    b: float
    op: str = "add"


@app.get("/")
def root():
    return {
        "service": "python-api",
        "language": "Python (FastAPI)",
        "version": "2.0.0-HOTSWAP",
        "port": os.getenv("PORT"),
        "message": "무중단 교체 완료! Python API v2 서비스가 중단 없이 업데이트되었습니다.",
        "new_features": ["습도(humidity) 데이터 추가", "거듭제곱(pow) 연산 추가"],
        "endpoints": ["GET /", "GET /health", "GET /weather?city=Seoul", "POST /calculate"],
    }


@app.get("/health")
def health():
    return {"status": "UP", "version": "2.0.0-HOTSWAP", "timestamp": datetime.now(timezone.utc).isoformat()}


@app.get("/weather")
def get_weather(city: str = "Seoul"):
    forecasts = {
        "Seoul": {"temp_c": 18.5, "humidity": "48%", "condition": "Sunny"},
        "Busan": {"temp_c": 21.0, "humidity": "62%", "condition": "Breezy"},
        "Jeju": {"temp_c": 22.3, "humidity": "65%", "condition": "Partly Cloudy"},
    }
    data = forecasts.get(city, {"temp_c": 19.0, "humidity": "50%", "condition": "Clear"})
    return {"city": city, "version": "2.0.0-HOTSWAP", **data}


@app.post("/calculate")
def calculate(req: CalcRequest):
    ops = {
        "add": req.a + req.b,
        "sub": req.a - req.b,
        "mul": req.a * req.b,
        "div": req.a / req.b if req.b != 0 else None,
        "pow": req.a ** req.b,
    }
    return {"version": "2.0.0-HOTSWAP", "operation": req.op, "result": ops.get(req.op)}
