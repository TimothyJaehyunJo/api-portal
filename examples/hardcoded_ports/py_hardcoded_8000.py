"""Python FastAPI service with a HARDCODED port 8000 (already used on this host)."""
from fastapi import FastAPI
import uvicorn

VERSION = "1.0.0"
app = FastAPI()


@app.get("/")
def root():
    return {"service": "hardcoded-python", "hardcoded_port": 8000, "version": VERSION}


@app.get("/health")
def health():
    return {"status": "UP", "version": VERSION}


if __name__ == "__main__":
    uvicorn.run(app, host="127.0.0.1", port=8000)
