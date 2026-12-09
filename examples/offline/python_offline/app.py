import datetime as dt
import os
import humanize
from fastapi import FastAPI

app = FastAPI(title="Python Offline Wheels Sample")


@app.get("/health")
def health():
    return {
        "status": "UP",
        "mode": "offline-wheels",
        "port": os.getenv("PORT", "unknown"),
    }


@app.get("/")
def root():
    return {
        "service": "python-offline",
        "humanized_size": humanize.naturalsize(128_000_000, binary=True),
        "humanized_time": humanize.naturaltime(dt.timedelta(minutes=5)),
    }
