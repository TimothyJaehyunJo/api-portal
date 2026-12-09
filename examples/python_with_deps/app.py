import datetime as dt
import os
import humanize
from fastapi import FastAPI
from pydantic import BaseModel

app = FastAPI(title="Python External Deps Sample")


class FormatRequest(BaseModel):
    bytes_size: int = 1048576
    seconds_ago: int = 3600


@app.get("/health")
def health():
    return {
        "status": "UP",
        "runtime": "python-uv-venv",
        "port": os.getenv("PORT", "unknown"),
    }


@app.get("/")
def root():
    return {
        "service": "python-with-deps",
        "humanized_size": humanize.naturalsize(42_500_000, binary=True),
        "humanized_time": humanize.naturaltime(dt.timedelta(minutes=12)),
    }


@app.post("/format")
def format_values(req: FormatRequest):
    return {
        "size": humanize.naturalsize(req.bytes_size, binary=True),
        "relative_time": humanize.naturaltime(dt.timedelta(seconds=req.seconds_ago)),
    }
