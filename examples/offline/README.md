# 오프라인(폐쇄망) 환경용 샘플 패키지 (`examples/offline/`)

인터넷에서 외부 라이브러리(PyPI, npm, Maven)를 내려받을 수 없는 환경에서 바로 업로드·실행할 수 있는 샘플입니다.

## 1. Java — Fat / Uber JAR (`java_fatjar/`)
- **원리**: 외부 의존성 클래스까지 하나의 실행형 `.jar`에 모두 포함해 인터넷 없이 `java -jar`로 실행합니다.
- **파일**: [offline-fatjar.jar](java_fatjar/offline-fatjar.jar) (소스: [OfflineFatApp.java](java_fatjar/src/offline/OfflineFatApp.java), [ResponseFormatter.java](java_fatjar/src/offline/util/ResponseFormatter.java))

## 2. Node.js — `node_modules` 동봉 ZIP (`nodejs_offline/`)
- **원리**: `pod_manager.rs`는 Pod 디렉터리에 `node_modules`가 이미 존재하면 `npm install`을 건너뛰고 즉시 실행합니다.
- **구성**: `server.js` + `package.json` + `package-lock.json` + `node_modules/`
- **파일**: [nodejs_offline.zip](nodejs_offline/nodejs_offline.zip)

## 3. Python — 로컬 `wheels/` + `--no-index` ZIP (`python_offline/`)
- **원리**: `requirements.txt` 상단에 `--no-index`와 `--find-links ./wheels`를 지정해 `uv pip install`이 외부 PyPI에 접속하지 않고 동봉된 `.whl` 파일만으로 `.venv`를 구성합니다.
- **구성**: `app.py` + `requirements.txt` + `wheels/` (Python 3.11 Linux `x86_64` 기준 `fastapi`, `uvicorn`, `pydantic`, `humanize` 및 하위 의존성 15개 wheel)
- **파일**: [python_offline.zip](python_offline/python_offline.zip)

> **참고**: Python/Node.js에 네이티브 확장(`.whl` / `.node`)이 포함된 경우, 타깃 실행 환경(OS 및 Python 버전, 예: Docker 컨테이너 Debian `Python 3.11` `x86_64`)에 맞춰 wheel/`node_modules`를 미리 받아야 합니다.
