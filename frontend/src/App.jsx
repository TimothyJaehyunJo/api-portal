import React, { useCallback, useEffect, useMemo, useState } from "react";
import {
  Activity,
  AlertTriangle,
  ArrowUpCircle,
  CheckCircle2,
  Code2,
  Cpu,
  Database,
  ExternalLink,
  FileCode2,
  HardDrive,
  Layers,
  Play,
  Plus,
  RefreshCw,
  RotateCw,
  Send,
  Server,
  Sparkles,
  Square,
  Terminal,
  Trash2,
  Upload,
  X,
  Zap,
} from "lucide-react";
import {
  Area,
  AreaChart,
  CartesianGrid,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from "recharts";

// Same-origin relative base: Nginx (5173) proxies /api, /gateway, /docs -> Rust backend2 (8900)
const API_BASE = import.meta.env.VITE_API_BASE || "";

const RUNTIME_META = {
  python: {
    label: "Python",
    badge: "bg-sky-500/15 text-sky-300 border-sky-500/30",
    extHint: ".py 또는 requirements.txt 포함 .zip",
    v2SampleKey: "python_v2",
  },
  nodejs: {
    label: "Node.js",
    badge: "bg-emerald-500/15 text-emerald-300 border-emerald-500/30",
    extHint: ".js / .mjs 또는 package.json 포함 .zip",
    v2SampleKey: "nodejs_v2",
  },
  java: {
    label: "Java",
    badge: "bg-amber-500/15 text-amber-300 border-amber-500/30",
    extHint: ".java, 실행형 .jar 또는 멀티 클래스 .zip",
    v2SampleKey: "java_v2",
  },
};

function formatUptime(sec) {
  if (sec == null) return "-";
  if (sec < 60) return `${Math.floor(sec)}초`;
  if (sec < 3600) return `${Math.floor(sec / 60)}분 ${Math.floor(sec % 60)}초`;
  const h = Math.floor(sec / 3600);
  const m = Math.floor((sec % 3600) / 60);
  return `${h}시간 ${m}분`;
}

export default function App() {
  const [overview, setOverview] = useState(null);
  const [samples, setSamples] = useState([]);
  const [loading, setLoading] = useState(true);
  const [actionBusyId, setActionBusyId] = useState(null);
  const [banner, setBanner] = useState(null);

  const [runtimeFilter, setRuntimeFilter] = useState("ALL");
  const [statusFilter, setStatusFilter] = useState("ALL");

  // Selected service detail drawer
  const [selectedId, setSelectedId] = useState(null);
  const [detail, setDetail] = useState(null);
  const [logs, setLogs] = useState(null);
  const [activeTab, setActiveTab] = useState("health"); // health | tester | logs | history

  // API Tester state
  const [testMethod, setTestMethod] = useState("GET");
  const [testPath, setTestPath] = useState("/");
  const [testBody, setTestBody] = useState('{\n  "a": 12,\n  "b": 8,\n  "op": "add"\n}');
  const [testResult, setTestResult] = useState(null);
  const [testBusy, setTestBusy] = useState(false);

  // Modals
  const [showCreateModal, setShowCreateModal] = useState(false);
  const [hotSwapTarget, setHotSwapTarget] = useState(null);

  // Create form state
  const [formName, setFormName] = useState("");
  const [formSlug, setFormSlug] = useState("");
  const [formRuntime, setFormRuntime] = useState("python");
  const [formHealthPath, setFormHealthPath] = useState("/health");
  const [formEntrypoint, setFormEntrypoint] = useState("");
  const [formDesc, setFormDesc] = useState("");
  const [formReplicas, setFormReplicas] = useState(2);
  const [formLbStrategy, setFormLbStrategy] = useState("round_robin");
  const [formRlEnabled, setFormRlEnabled] = useState(false);
  const [formRlRps, setFormRlRps] = useState(10);
  const [formRlBurst, setFormRlBurst] = useState(20);
  const [formFile, setFormFile] = useState(null);
  const [submitting, setSubmitting] = useState(false);

  // Selected service Pod / Balancer / RateLimit controls
  const [rlDraftEnabled, setRlDraftEnabled] = useState(false);
  const [rlDraftRps, setRlDraftRps] = useState(10);
  const [rlDraftBurst, setRlDraftBurst] = useState(20);
  const [rlDraftKey, setRlDraftKey] = useState("global");

  // Hot-swap form state
  const [swapFile, setSwapFile] = useState(null);
  const [swapEntrypoint, setSwapEntrypoint] = useState("");

  const notify = (type, text) => {
    setBanner({ type, text });
    setTimeout(() => {
      setBanner((prev) => (prev?.text === text ? null : prev));
    }, 5500);
  };

  const fetchOverview = useCallback(async (refreshNow = false) => {
    try {
      const res = await fetch(
        `${API_BASE}/api/health/overview${refreshNow ? "?refresh=true" : ""}`
      );
      if (!res.ok) throw new Error(`서버 응답 오류 (${res.status})`);
      const data = await res.json();
      setOverview(data);
    } catch (err) {
      notify("error", `대시보드 상태 조회 실패: ${err.message}`);
    } finally {
      setLoading(false);
    }
  }, []);

  const fetchSamples = useCallback(async () => {
    try {
      const res = await fetch(`${API_BASE}/api/samples`);
      if (res.ok) setSamples(await res.json());
    } catch {
      // ignore
    }
  }, []);

  const fetchDetailAndLogs = useCallback(async (serviceId) => {
    if (!serviceId) return;
    try {
      const [detRes, logRes] = await Promise.all([
        fetch(`${API_BASE}/api/services/${serviceId}`),
        fetch(`${API_BASE}/api/services/${serviceId}/logs`),
      ]);
      if (detRes.ok) {
        const detData = await detRes.json();
        setDetail(detData);
        setRlDraftEnabled(Boolean(detData.rate_limit_enabled));
        setRlDraftRps(detData.rate_limit_rps ?? 10);
        setRlDraftBurst(detData.rate_limit_burst ?? 20);
        setRlDraftKey(detData.rate_limit_key || "global");
      }
      if (logRes.ok) setLogs(await logRes.json());
    } catch {
      // ignore transient error
    }
  }, []);

  useEffect(() => {
    fetchOverview();
    fetchSamples();
    const timer = setInterval(() => {
      fetchOverview(false);
    }, 4000);
    return () => clearInterval(timer);
  }, [fetchOverview, fetchSamples]);

  useEffect(() => {
    if (!selectedId) {
      setDetail(null);
      setLogs(null);
      return;
    }
    fetchDetailAndLogs(selectedId);
    const timer = setInterval(() => fetchDetailAndLogs(selectedId), 4000);
    return () => clearInterval(timer);
  }, [selectedId, fetchDetailAndLogs]);

  const filteredServices = useMemo(() => {
    if (!overview?.services) return [];
    return overview.services.filter((svc) => {
      if (runtimeFilter !== "ALL" && svc.runtime !== runtimeFilter) return false;
      if (statusFilter !== "ALL" && svc.status !== statusFilter) return false;
      return true;
    });
  }, [overview, runtimeFilter, statusFilter]);

  const handleLifecycle = async (svc, action) => {
    setActionBusyId(`${svc.id}:${action}`);
    try {
      const res = await fetch(`${API_BASE}/api/services/${svc.id}/${action}`, {
        method: "POST",
      });
      const payload = await res.json();
      if (!res.ok) throw new Error(payload.detail || "요청 실패");
      const labelMap = { start: "시작", stop: "중지", restart: "무중단 재시작" };
      notify("success", `[${svc.name}] 서비스 ${labelMap[action]} 완료`);
      await fetchOverview(false);
      if (selectedId === svc.id) await fetchDetailAndLogs(svc.id);
    } catch (err) {
      notify("error", err.message);
    } finally {
      setActionBusyId(null);
    }
  };

  const handleDelete = async (svc) => {
    if (!window.confirm(`'${svc.name}' 서비스를 중지하고 레지스트리에서 삭제하시겠습니까?`)) return;
    setActionBusyId(`${svc.id}:delete`);
    try {
      const res = await fetch(`${API_BASE}/api/services/${svc.id}`, {
        method: "DELETE",
      });
      if (!res.ok) throw new Error("삭제 실패");
      if (selectedId === svc.id) setSelectedId(null);
      notify("success", `'${svc.name}' 서비스가 삭제되었습니다.`);
      await fetchOverview(false);
    } catch (err) {
      notify("error", err.message);
    } finally {
      setActionBusyId(null);
    }
  };

  const handleCreateSubmit = async (e) => {
    e.preventDefault();
    if (!formFile) {
      notify("error", "업로드할 소스코드 파일을 선택해주세요.");
      return;
    }
    setSubmitting(true);
    try {
      const fd = new FormData();
      fd.append("name", formName.trim());
      fd.append("runtime", formRuntime);
      if (formSlug.trim()) fd.append("slug", formSlug.trim());
      fd.append("health_path", formHealthPath.trim() || "/");
      if (formEntrypoint.trim()) fd.append("entrypoint", formEntrypoint.trim());
      fd.append("description", formDesc.trim());
      fd.append("replicas", String(formReplicas));
      fd.append("lb_strategy", formLbStrategy);
      fd.append("rate_limit_enabled", String(formRlEnabled));
      fd.append("rate_limit_rps", String(formRlRps));
      fd.append("rate_limit_burst", String(formRlBurst));
      fd.append("auto_start", "true");
      fd.append("file", formFile);

      const res = await fetch(`${API_BASE}/api/services`, {
        method: "POST",
        body: fd,
      });
      const payload = await res.json();
      if (!res.ok) throw new Error(payload.detail || "업로드 실패");

      notify("success", `'${payload.name}' 서비스가 빌드 및 서빙을 시작했습니다! (${payload.gateway_url})`);
      setShowCreateModal(false);
      setFormName("");
      setFormSlug("");
      setFormDesc("");
      setFormEntrypoint("");
      setFormFile(null);
      await fetchOverview(true);
      setSelectedId(payload.id);
    } catch (err) {
      notify("error", err.message);
    } finally {
      setSubmitting(false);
    }
  };

  const handleHotSwapSubmit = async (e) => {
    e.preventDefault();
    if (!hotSwapTarget || !swapFile) {
      notify("error", "교체할 새 소스코드 파일을 선택해주세요.");
      return;
    }
    setSubmitting(true);
    try {
      const fd = new FormData();
      if (swapEntrypoint.trim()) fd.append("entrypoint", swapEntrypoint.trim());
      fd.append("file", swapFile);

      const res = await fetch(`${API_BASE}/api/services/${hotSwapTarget.id}/deploy`, {
        method: "POST",
        body: fd,
      });
      const payload = await res.json();
      if (!res.ok) throw new Error(payload.detail || "무중단 교체 실패");

      notify(
        "success",
        `무중단 교체 완료! [${payload.name}] 트래픽이 v${payload.active_version} (Port ${payload.active_port})으로 중단 없이 전환되었습니다.`
      );
      setHotSwapTarget(null);
      setSwapFile(null);
      setSwapEntrypoint("");
      await fetchOverview(true);
      setSelectedId(payload.id);
      await fetchDetailAndLogs(payload.id);
    } catch (err) {
      notify("error", err.message);
    } finally {
      setSubmitting(false);
    }
  };

  const handleHotSwapWithV2Sample = async (svc) => {
    const sampleKey = RUNTIME_META[svc.runtime]?.v2SampleKey;
    if (!sampleKey) return;
    setSubmitting(true);
    try {
      const res = await fetch(
        `${API_BASE}/api/samples/${sampleKey}/deploy?target_service_id_or_slug=${svc.id}`,
        { method: "POST" }
      );
      const payload = await res.json();
      if (!res.ok) throw new Error(payload.detail || "샘플 핫스왑 실패");
      notify(
        "success",
        `무중단 샘플 v2 핫스왑 성공! [${payload.name}] -> v${payload.active_version} (Port ${payload.active_port})`
      );
      setHotSwapTarget(null);
      await fetchOverview(true);
      setSelectedId(payload.id);
      await fetchDetailAndLogs(payload.id);
    } catch (err) {
      notify("error", err.message);
    } finally {
      setSubmitting(false);
    }
  };

  const handleDeployAllStarterSamples = async () => {
    setActionBusyId("deploy-samples");
    try {
      for (const key of ["python_v1", "nodejs_v1", "java_v1"]) {
        const res = await fetch(`${API_BASE}/api/samples/${key}/deploy`, {
          method: "POST",
        });
        if (!res.ok) {
          const err = await res.json();
          throw new Error(err.detail || `${key} 배포 실패`);
        }
      }
      notify("success", "Python, Node.js, Java 3종 샘플 API 서비스가 모두 빌드 및 기동되었습니다!");
      await fetchOverview(true);
    } catch (err) {
      notify("error", err.message);
    } finally {
      setActionBusyId(null);
    }
  };

  const preloadSampleIntoFile = (sampleKey) => {
    const item = samples.find((s) => s.key === sampleKey);
    if (!item) return;
    const blob = new Blob([item.code], { type: "text/plain;charset=utf-8" });
    const file = new File([blob], item.filename, { type: "text/plain" });
    setFormRuntime(item.runtime);
    setFormName(item.title.replace(" (v1)", ""));
    setFormHealthPath(item.health_path);
    setFormDesc(item.description);
    setFormFile(file);
  };

  const handleScalePods = async (svcId, nextReplicas) => {
    const target = Math.max(1, Math.min(16, nextReplicas));
    setActionBusyId(`${svcId}:scale`);
    try {
      const res = await fetch(`${API_BASE}/api/services/${svcId}/scale`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ replicas: target }),
      });
      const payload = await res.json();
      if (!res.ok) throw new Error(payload.detail || "Pod 스케일링 실패");
      notify("success", `Pod 스케일링 완료 (${payload.running_pods}/${payload.replicas} Pods 가동 중)`);
      await fetchOverview(false);
      await fetchDetailAndLogs(svcId);
    } catch (err) {
      notify("error", err.message);
    } finally {
      setActionBusyId(null);
    }
  };

  const handleUpdateBalancer = async (svcId, strategy) => {
    setActionBusyId(`${svcId}:balancer`);
    try {
      const res = await fetch(`${API_BASE}/api/services/${svcId}/balancer`, {
        method: "PUT",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ strategy }),
      });
      const payload = await res.json();
      if (!res.ok) throw new Error(payload.detail || "로드밸런서 변경 실패");
      notify("success", `로드밸런서 전략이 '${payload.lb_strategy}'로 변경되었습니다.`);
      await fetchOverview(false);
      await fetchDetailAndLogs(svcId);
    } catch (err) {
      notify("error", err.message);
    } finally {
      setActionBusyId(null);
    }
  };

  const handleUpdateRateLimit = async (svcId) => {
    setActionBusyId(`${svcId}:ratelimit`);
    try {
      const res = await fetch(`${API_BASE}/api/services/${svcId}/rate-limit`, {
        method: "PUT",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          enabled: rlDraftEnabled,
          rps: Number(rlDraftRps) || 10,
          burst: Number(rlDraftBurst) || 20,
          key: rlDraftKey,
        }),
      });
      const payload = await res.json();
      if (!res.ok) throw new Error(payload.detail || "Rate Limit 설정 실패");
      notify(
        "success",
        payload.rate_limit_enabled
          ? `Rate Limit 활성화 (${payload.rate_limit_rps} req/s, burst ${payload.rate_limit_burst})`
          : "Rate Limit 비활성화됨"
      );
      await fetchOverview(false);
      await fetchDetailAndLogs(svcId);
    } catch (err) {
      notify("error", err.message);
    } finally {
      setActionBusyId(null);
    }
  };

  const handleInvokeTest = async (e) => {
    e.preventDefault();
    if (!detail) return;
    setTestBusy(true);
    setTestResult(null);
    try {
      let parsedBody = undefined;
      if (["POST", "PUT", "PATCH"].includes(testMethod) && testBody.trim()) {
        parsedBody = JSON.parse(testBody);
      }
      const res = await fetch(`${API_BASE}/api/services/${detail.id}/invoke`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          method: testMethod,
          path: testPath || "/",
          json_body: parsedBody,
        }),
      });
      const data = await res.json();
      if (!res.ok) throw new Error(data.detail || "호출 실패");
      setTestResult(data);
      fetchOverview(false);
    } catch (err) {
      notify("error", `API 호출 오류: ${err.message}`);
    } finally {
      setTestBusy(false);
    }
  };

  const chartData = useMemo(() => {
    if (!detail?.recent_health) return [];
    return detail.recent_health.map((item) => ({
      time: new Date(item.checked_at).toLocaleTimeString("ko-KR", {
        hour12: false,
        hour: "2-digit",
        minute: "2-digit",
        second: "2-digit",
      }),
      latency: item.latency_ms ?? 0,
      memory: item.memory_mb ?? 0,
    }));
  }, [detail]);

  return (
    <div className="min-h-screen bg-slate-950 text-slate-100 flex flex-col">
      {/* Header */}
      <header className="border-b border-slate-800 bg-slate-900/80 backdrop-blur sticky top-0 z-30">
        <div className="max-w-7xl mx-auto px-6 py-4 flex flex-wrap items-center justify-between gap-4">
          <div className="flex items-center gap-3">
            <div className="w-10 h-10 rounded-xl bg-gradient-to-br from-indigo-500 to-cyan-400 flex items-center justify-center shadow-lg shadow-indigo-500/20">
              <Layers className="w-6 h-6 text-slate-950 stroke-[2.3]" />
            </div>
            <div>
              <div className="flex items-center gap-2.5">
                <h1 className="text-lg font-bold tracking-tight text-white">
                  PolyServe API Portal
                </h1>
                <span className="text-xs px-2 py-0.5 rounded-full bg-indigo-500/15 text-indigo-300 border border-indigo-500/30 font-medium">
                  Zero-Downtime Gateway
                </span>
              </div>
              <p className="text-xs text-slate-400">
                Python · Node.js · Java 멀티 런타임 API 서빙 & 실시간 Health 모니터링 포탈
              </p>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2.5">
            {/* PostgreSQL Registry Pill */}
            <div
              className={`flex items-center gap-2 px-3 py-1.5 rounded-lg border text-xs font-medium ${
                overview?.postgres?.connected
                  ? "bg-emerald-500/10 border-emerald-500/30 text-emerald-300"
                  : "bg-rose-500/10 border-rose-500/30 text-rose-300"
              }`}
              title={overview?.postgres?.version || "PostgreSQL Registry"}
            >
              <Database className="w-3.5 h-3.5" />
              <span>
                PostgreSQL Registry:{" "}
                {overview?.postgres?.connected ? "정상 연결" : "연결 확인 필요"}
              </span>
            </div>

            <button
              onClick={() => fetchOverview(true)}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-slate-800 hover:bg-slate-700 border border-slate-700 text-xs font-medium text-slate-200 transition cursor-pointer"
            >
              <RefreshCw className="w-3.5 h-3.5" />
              즉시 헬스체크
            </button>

            <a
              href={`${API_BASE}/docs`}
              target="_blank"
              rel="noreferrer"
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-amber-500/15 hover:bg-amber-500/25 border border-amber-500/30 text-xs font-semibold text-amber-300 transition"
            >
              <FileCode2 className="w-3.5 h-3.5" />
              Swagger API 문서 (/docs)
              <ExternalLink className="w-3 h-3" />
            </a>

            <button
              onClick={() => setShowCreateModal(true)}
              className="flex items-center gap-1.5 px-4 py-1.5 rounded-lg bg-indigo-600 hover:bg-indigo-500 text-xs font-semibold text-white shadow-lg shadow-indigo-600/25 transition cursor-pointer"
            >
              <Plus className="w-4 h-4" />
              신규 API 코드 업로드
            </button>
          </div>
        </div>
      </header>

      {/* Notification Banner */}
      {banner && (
        <div className="max-w-7xl mx-auto w-full px-6 pt-4">
          <div
            className={`px-4 py-3 rounded-xl border flex items-center justify-between text-sm ${
              banner.type === "error"
                ? "bg-rose-950/70 border-rose-500/40 text-rose-200"
                : "bg-emerald-950/70 border-emerald-500/40 text-emerald-200"
            }`}
          >
            <span>{banner.text}</span>
            <button onClick={() => setBanner(null)} className="opacity-70 hover:opacity-100 cursor-pointer">
              <X className="w-4 h-4" />
            </button>
          </div>
        </div>
      )}

      {/* Main Content */}
      <main className="max-w-7xl mx-auto w-full px-6 py-6 flex-1 space-y-6">
        {/* Global Health Summary Cards */}
        <section className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-4">
          <div className="bg-slate-900/90 border border-slate-800 rounded-2xl p-4">
            <div className="flex items-center justify-between text-slate-400 text-xs font-medium">
              <span>전체 등록 서비스 / 실행 중</span>
              <Server className="w-4 h-4 text-indigo-400" />
            </div>
            <div className="mt-2 flex items-baseline gap-2">
              <span className="text-2xl font-bold text-white">
                {overview?.running_services ?? 0}
              </span>
              <span className="text-sm text-slate-400">
                / 총 {overview?.total_services ?? 0}개
              </span>
            </div>
            <div className="mt-2 text-xs text-slate-400">
              중지됨: {overview?.stopped_services ?? 0}개
            </div>
          </div>

          <div className="bg-slate-900/90 border border-slate-800 rounded-2xl p-4">
            <div className="flex items-center justify-between text-slate-400 text-xs font-medium">
              <span>서비스 Health 상태</span>
              <Activity className="w-4 h-4 text-emerald-400" />
            </div>
            <div className="mt-2 flex items-baseline gap-3">
              <span className="text-2xl font-bold text-emerald-400">
                {overview?.healthy_services ?? 0} 정상
              </span>
              {(overview?.unhealthy_services ?? 0) > 0 && (
                <span className="text-sm font-semibold text-rose-400">
                  {overview.unhealthy_services} 이상
                </span>
              )}
            </div>
            <div className="mt-2 text-xs text-slate-400">
              주기적 자동 HTTP 프로브 및 프로세스 트리 감시
            </div>
          </div>

          <div className="bg-slate-900/90 border border-slate-800 rounded-2xl p-4">
            <div className="flex items-center justify-between text-slate-400 text-xs font-medium">
              <span>평균 응답 지연시간 / 누적 호출</span>
              <Zap className="w-4 h-4 text-cyan-400" />
            </div>
            <div className="mt-2 flex items-baseline gap-2">
              <span className="text-2xl font-bold text-white">
                {overview?.avg_latency_ms != null ? `${overview.avg_latency_ms} ms` : "-"}
              </span>
            </div>
            <div className="mt-2 text-xs text-slate-400">
              게이트웨이 누적 처리: {overview?.total_gateway_requests ?? 0}건
            </div>
          </div>

          <div className="bg-slate-900/90 border border-slate-800 rounded-2xl p-4">
            <div className="flex items-center justify-between text-slate-400 text-xs font-medium">
              <span>런타임 리소스 (CPU / RAM)</span>
              <Cpu className="w-4 h-4 text-violet-400" />
            </div>
            <div className="mt-2 flex items-baseline gap-2">
              <span className="text-2xl font-bold text-white">
                {overview?.total_memory_mb ?? 0} MB
              </span>
              <span className="text-xs text-slate-400">
                ({overview?.total_cpu_percent ?? 0}% CPU)
              </span>
            </div>
            <div className="mt-2 text-xs text-slate-400 truncate">
              {overview?.postgres?.version || "PostgreSQL Registry"}
            </div>
          </div>
        </section>

        {/* Filter & Quick Sample Bar */}
        <section className="flex flex-wrap items-center justify-between gap-3 bg-slate-900/60 border border-slate-800/80 rounded-2xl px-4 py-3">
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-xs text-slate-400 mr-1">런타임:</span>
            {["ALL", "python", "nodejs", "java"].map((rt) => (
              <button
                key={rt}
                onClick={() => setRuntimeFilter(rt)}
                className={`px-3 py-1 rounded-lg text-xs font-medium transition cursor-pointer ${
                  runtimeFilter === rt
                    ? "bg-indigo-600 text-white"
                    : "bg-slate-800/80 text-slate-300 hover:bg-slate-700"
                }`}
              >
                {rt === "ALL" ? "전체 언어" : RUNTIME_META[rt].label}
              </button>
            ))}

            <span className="text-xs text-slate-400 ml-3 mr-1">상태:</span>
            {["ALL", "RUNNING", "STOPPED", "ERROR"].map((st) => (
              <button
                key={st}
                onClick={() => setStatusFilter(st)}
                className={`px-2.5 py-1 rounded-lg text-xs font-medium transition cursor-pointer ${
                  statusFilter === st
                    ? "bg-slate-700 text-white border border-slate-500"
                    : "bg-slate-800/60 text-slate-400 hover:bg-slate-800"
                }`}
              >
                {st === "ALL" ? "전체" : st}
              </button>
            ))}
          </div>

          <button
            onClick={handleDeployAllStarterSamples}
            disabled={actionBusyId === "deploy-samples"}
            className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-gradient-to-r from-cyan-600/20 to-indigo-600/20 hover:from-cyan-600/30 hover:to-indigo-600/30 border border-cyan-500/30 text-xs font-medium text-cyan-200 transition cursor-pointer disabled:opacity-50"
          >
            <Sparkles className="w-3.5 h-3.5 text-cyan-400" />
            {actionBusyId === "deploy-samples"
              ? "3종 샘플 빌드 및 기동 중..."
              : "Python · Node.js · Java 3종 샘플 원클릭 배포"}
          </button>
        </section>

        {/* Main Grid: Service Cards + Selected Service Telemetry Panel */}
        <section className="grid grid-cols-1 lg:grid-cols-12 gap-6 items-start">
          {/* Services List */}
          <div className={selectedId ? "lg:col-span-7 space-y-3" : "lg:col-span-12 space-y-3"}>
            {loading ? (
              <div className="bg-slate-900 border border-slate-800 rounded-2xl p-12 text-center text-slate-400 text-sm">
                서비스 레지스트리 및 헬스 정보를 불러오는 중입니다...
              </div>
            ) : filteredServices.length === 0 ? (
              <div className="bg-slate-900/80 border border-dashed border-slate-800 rounded-2xl p-12 text-center space-y-4">
                <Code2 className="w-10 h-10 text-indigo-400 mx-auto" />
                <div>
                  <h3 className="text-base font-semibold text-white">
                    등록된 API 서비스가 없습니다
                  </h3>
                  <p className="text-xs text-slate-400 mt-1">
                    Python(.py), Node.js(.js), Java(.java/.jar) 소스코드를 업로드하거나 3종 샘플 원클릭 배포를 실행해보세요.
                  </p>
                </div>
                <div className="flex justify-center gap-3">
                  <button
                    onClick={() => setShowCreateModal(true)}
                    className="px-4 py-2 rounded-xl bg-indigo-600 hover:bg-indigo-500 text-xs font-semibold text-white cursor-pointer"
                  >
                    신규 API 코드 업로드
                  </button>
                  <button
                    onClick={handleDeployAllStarterSamples}
                    disabled={actionBusyId === "deploy-samples"}
                    className="px-4 py-2 rounded-xl bg-slate-800 hover:bg-slate-700 border border-slate-700 text-xs font-semibold text-cyan-300 cursor-pointer"
                  >
                    3종 샘플 즉시 배포
                  </button>
                </div>
              </div>
            ) : (
              filteredServices.map((svc) => {
                const rt = RUNTIME_META[svc.runtime] || RUNTIME_META.python;
                const isSelected = selectedId === svc.id;
                const isRunning = svc.status === "RUNNING";

                return (
                  <div
                    key={svc.id}
                    onClick={() => setSelectedId(svc.id)}
                    className={`rounded-2xl border p-4 transition cursor-pointer ${
                      isSelected
                        ? "bg-slate-900 border-indigo-500/70 shadow-lg shadow-indigo-500/10"
                        : "bg-slate-900/75 border-slate-800 hover:border-slate-700"
                    }`}
                  >
                    <div className="flex flex-wrap items-start justify-between gap-3">
                      <div className="space-y-1">
                        <div className="flex flex-wrap items-center gap-2">
                          <span
                            className={`text-[11px] font-semibold px-2.5 py-0.5 rounded-md border ${rt.badge}`}
                          >
                            {rt.label}
                          </span>
                          <h3 className="text-base font-bold text-white">{svc.name}</h3>
                          <span className="text-xs font-mono px-2 py-0.5 rounded bg-slate-800 text-indigo-300 border border-slate-700">
                            v{svc.active_version}
                          </span>

                          {/* Health Status Badge */}
                          {isRunning && svc.is_healthy ? (
                            <span className="inline-flex items-center gap-1.5 text-xs font-medium px-2.5 py-0.5 rounded-full bg-emerald-500/15 text-emerald-300 border border-emerald-500/30">
                              <span className="w-2 h-2 rounded-full bg-emerald-400 animate-pulse" />
                              HEALTHY (RUNNING)
                            </span>
                          ) : isRunning && !svc.is_healthy ? (
                            <span className="inline-flex items-center gap-1.5 text-xs font-medium px-2.5 py-0.5 rounded-full bg-amber-500/15 text-amber-300 border border-amber-500/30">
                              <AlertTriangle className="w-3 h-3" />
                              UNHEALTHY
                            </span>
                          ) : svc.status === "ERROR" ? (
                            <span className="inline-flex items-center gap-1 text-xs font-medium px-2.5 py-0.5 rounded-full bg-rose-500/15 text-rose-300 border border-rose-500/30">
                              ERROR
                            </span>
                          ) : (
                            <span className="inline-flex items-center gap-1 text-xs font-medium px-2.5 py-0.5 rounded-full bg-slate-800 text-slate-400 border border-slate-700">
                              STOPPED
                            </span>
                          )}
                        </div>

                        <div className="flex flex-wrap items-center gap-3 text-xs text-slate-400">
                          <a
                            href={`${API_BASE}${svc.gateway_url}`}
                            target="_blank"
                            rel="noreferrer"
                            onClick={(e) => e.stopPropagation()}
                            className="font-mono text-cyan-300 hover:underline inline-flex items-center gap-1"
                          >
                            {svc.gateway_url}
                            <ExternalLink className="w-3 h-3" />
                          </a>
                          <span>• 엔트리: {svc.entrypoint}</span>
                          {svc.replicas != null && (
                            <span className="px-1.5 py-0.5 rounded bg-cyan-500/10 text-cyan-300 border border-cyan-500/20">
                              Pods: {svc.healthy_pods ?? svc.running_pods ?? 0}/{svc.replicas} ({svc.lb_strategy || "round_robin"})
                            </span>
                          )}
                          {svc.rate_limit_enabled && (
                            <span className="px-1.5 py-0.5 rounded bg-rose-500/10 text-rose-300 border border-rose-500/20">
                              RL: {svc.rate_limit_rps}/s (429: {svc.rate_limited_requests ?? 0})
                            </span>
                          )}
                          {svc.active_port && <span>• 대표포트: {svc.active_port}</span>}
                          {svc.active_pid && <span>• PID: {svc.active_pid}</span>}
                        </div>
                      </div>

                      {/* Lifecycle & Hot-Swap Buttons */}
                      <div
                        className="flex flex-wrap items-center gap-1.5"
                        onClick={(e) => e.stopPropagation()}
                      >
                        {!isRunning ? (
                          <button
                            onClick={() => handleLifecycle(svc, "start")}
                            disabled={!!actionBusyId}
                            className="flex items-center gap-1 px-2.5 py-1.5 rounded-lg bg-emerald-600/20 hover:bg-emerald-600/35 border border-emerald-500/30 text-emerald-300 text-xs font-medium transition cursor-pointer disabled:opacity-50"
                          >
                            <Play className="w-3.5 h-3.5" />
                            시작
                          </button>
                        ) : (
                          <button
                            onClick={() => handleLifecycle(svc, "stop")}
                            disabled={!!actionBusyId}
                            className="flex items-center gap-1 px-2.5 py-1.5 rounded-lg bg-amber-600/20 hover:bg-amber-600/35 border border-amber-500/30 text-amber-300 text-xs font-medium transition cursor-pointer disabled:opacity-50"
                          >
                            <Square className="w-3.5 h-3.5" />
                            중지
                          </button>
                        )}

                        <button
                          onClick={() => handleLifecycle(svc, "restart")}
                          disabled={!!actionBusyId}
                          className="flex items-center gap-1 px-2.5 py-1.5 rounded-lg bg-slate-800 hover:bg-slate-700 border border-slate-700 text-slate-200 text-xs font-medium transition cursor-pointer disabled:opacity-50"
                          title="무중단 롤링 재시작"
                        >
                          <RotateCw className="w-3.5 h-3.5" />
                          재시작
                        </button>

                        <button
                          onClick={() => {
                            setHotSwapTarget(svc);
                            setSwapFile(null);
                            setSwapEntrypoint("");
                          }}
                          className="flex items-center gap-1 px-2.5 py-1.5 rounded-lg bg-indigo-600/25 hover:bg-indigo-600/40 border border-indigo-500/40 text-indigo-200 text-xs font-semibold transition cursor-pointer"
                          title="서비스 중단 없이 새 소스코드로 교체 (Blue-Green Hot-Swap)"
                        >
                          <ArrowUpCircle className="w-3.5 h-3.5 text-indigo-300" />
                          무중단 파일 교체
                        </button>

                        <button
                          onClick={() => handleDelete(svc)}
                          disabled={!!actionBusyId}
                          className="p-1.5 rounded-lg bg-slate-800/80 hover:bg-rose-950/80 border border-slate-700 hover:border-rose-500/40 text-slate-400 hover:text-rose-300 transition cursor-pointer"
                          title="서비스 삭제"
                        >
                          <Trash2 className="w-3.5 h-3.5" />
                        </button>
                      </div>
                    </div>

                    {/* Bottom Metrics Row */}
                    <div className="mt-3 pt-3 border-t border-slate-800/80 grid grid-cols-2 sm:grid-cols-4 gap-2 text-xs">
                      <div className="text-slate-400">
                        응답속도:{" "}
                        <span className="text-slate-100 font-semibold">
                          {svc.last_latency_ms != null ? `${svc.last_latency_ms} ms` : "-"}
                        </span>
                      </div>
                      <div className="text-slate-400">
                        메모리/CPU:{" "}
                        <span className="text-slate-100 font-semibold">
                          {svc.memory_mb} MB / {svc.cpu_percent}%
                        </span>
                      </div>
                      <div className="text-slate-400">
                        가동시간:{" "}
                        <span className="text-slate-100 font-semibold">
                          {formatUptime(svc.uptime_seconds)}
                        </span>
                      </div>
                      <div className="text-slate-400">
                        API 호출수:{" "}
                        <span className="text-slate-100 font-semibold">
                          {svc.total_requests}회
                        </span>
                      </div>
                    </div>

                    {svc.last_error && (
                      <div className="mt-2 px-3 py-1.5 rounded-lg bg-rose-950/60 border border-rose-500/30 text-rose-200 text-xs truncate">
                        오류: {svc.last_error}
                      </div>
                    )}
                  </div>
                );
              })
            )}
          </div>

          {/* Right Panel: Selected Service Health Telemetry, API Tester, Logs & Blue-Green History */}
          {selectedId && detail && (
            <aside className="lg:col-span-5 bg-slate-900 border border-slate-800 rounded-2xl overflow-hidden sticky top-24">
              <div className="px-5 py-4 border-b border-slate-800 flex items-center justify-between">
                <div>
                  <div className="flex items-center gap-2">
                    <h2 className="text-base font-bold text-white">{detail.name}</h2>
                    <span className="text-xs font-mono px-2 py-0.5 rounded bg-indigo-500/20 text-indigo-300">
                      v{detail.active_version}
                    </span>
                  </div>
                  <p className="text-xs text-slate-400 font-mono mt-0.5">
                    {API_BASE}
                    {detail.gateway_url}
                  </p>
                </div>
                <button
                  onClick={() => setSelectedId(null)}
                  className="p-1.5 rounded-lg hover:bg-slate-800 text-slate-400 cursor-pointer"
                >
                  <X className="w-4 h-4" />
                </button>
              </div>

              {/* Tabs */}
              <div className="grid grid-cols-4 border-b border-slate-800 text-xs font-medium bg-slate-950/40">
                {[
                  { id: "health", label: "헬스 차트" },
                  { id: "tester", label: "API 실행" },
                  { id: "history", label: "버전 이력" },
                  { id: "logs", label: "실시간 로그" },
                ].map((tab) => (
                  <button
                    key={tab.id}
                    onClick={() => setActiveTab(tab.id)}
                    className={`py-2.5 text-center border-b-2 transition cursor-pointer ${
                      activeTab === tab.id
                        ? "border-indigo-500 text-indigo-300 bg-indigo-500/5"
                        : "border-transparent text-slate-400 hover:text-slate-200"
                    }`}
                  >
                    {tab.label}
                  </button>
                ))}
              </div>

              <div className="p-5 max-h-[620px] overflow-y-auto space-y-4">
                {activeTab === "health" && (
                  <>
                    <div className="grid grid-cols-2 gap-3 text-xs">
                      <div className="bg-slate-950/60 border border-slate-800 rounded-xl p-3">
                        <span className="text-slate-400">헬스 프로브 경로</span>
                        <div className="font-mono text-sm text-cyan-300 mt-1">
                          GET {detail.health_path}
                        </div>
                      </div>
                      <div className="bg-slate-950/60 border border-slate-800 rounded-xl p-3">
                        <span className="text-slate-400">격리 Pod / 로드밸런서</span>
                        <div className="font-mono text-sm text-white mt-1">
                          {detail.running_pods ?? 0}/{detail.replicas ?? 1} Pods ({detail.lb_strategy || "round_robin"})
                        </div>
                      </div>
                    </div>

                    {/* Rust backend2: N-Pod Scaling, Load Balancer & Rate Limit Controls */}
                    <div className="bg-slate-950/70 border border-slate-800 rounded-xl p-3.5 space-y-3 text-xs">
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <span className="font-semibold text-indigo-300">Pod 스케일링 & 로드밸런서</span>
                        <div className="flex items-center gap-1.5">
                          <button
                            type="button"
                            disabled={!!actionBusyId || (detail.replicas ?? 1) <= 1}
                            onClick={() => handleScalePods(detail.id, (detail.replicas ?? 1) - 1)}
                            className="px-2 py-1 rounded bg-slate-800 hover:bg-slate-700 border border-slate-700 text-white cursor-pointer disabled:opacity-40"
                          >
                            -1 Pod
                          </button>
                          <span className="font-mono px-2 text-cyan-300">{detail.replicas ?? 1} Pods</span>
                          <button
                            type="button"
                            disabled={!!actionBusyId || (detail.replicas ?? 1) >= 16}
                            onClick={() => handleScalePods(detail.id, (detail.replicas ?? 1) + 1)}
                            className="px-2 py-1 rounded bg-indigo-600/30 hover:bg-indigo-600/50 border border-indigo-500/40 text-indigo-200 cursor-pointer disabled:opacity-40"
                          >
                            +1 Pod
                          </button>
                        </div>
                      </div>

                      <div className="flex items-center justify-between gap-2">
                        <span className="text-slate-400">분산 알고리즘</span>
                        <select
                          value={detail.lb_strategy || "round_robin"}
                          onChange={(e) => handleUpdateBalancer(detail.id, e.target.value)}
                          className="bg-slate-900 border border-slate-700 rounded-lg px-2.5 py-1 text-white font-mono"
                        >
                          <option value="round_robin">round_robin</option>
                          <option value="least_connections">least_connections</option>
                          <option value="random">random</option>
                          <option value="ip_hash">ip_hash</option>
                        </select>
                      </div>

                      {detail.pods && detail.pods.length > 0 && (
                        <div className="space-y-1 pt-1">
                          {detail.pods.map((pod) => (
                            <div
                              key={pod.id}
                              className="flex items-center justify-between px-2.5 py-1.5 rounded-lg bg-slate-900 border border-slate-800/80 font-mono text-[11px]"
                            >
                              <span className="text-slate-200">{pod.pod_name}</span>
                              <span className="text-slate-400">:{pod.port}</span>
                              <span className={pod.is_healthy ? "text-emerald-400" : "text-rose-400"}>
                                {pod.is_healthy ? "HEALTHY" : "UNHEALTHY"} • {pod.total_requests} req
                              </span>
                            </div>
                          ))}
                        </div>
                      )}

                      <div className="pt-2 border-t border-slate-800 space-y-2">
                        <div className="flex items-center justify-between">
                          <span className="font-semibold text-rose-300">API Rate Limit (Token Bucket)</span>
                          <label className="flex items-center gap-1.5 cursor-pointer">
                            <input
                              type="checkbox"
                              checked={rlDraftEnabled}
                              onChange={(e) => setRlDraftEnabled(e.target.checked)}
                            />
                            <span className="text-slate-200">{rlDraftEnabled ? "활성화" : "비활성화"}</span>
                          </label>
                        </div>
                        <div className="grid grid-cols-3 gap-2">
                          <div>
                            <span className="text-[10px] text-slate-400">초당 요청(RPS)</span>
                            <input
                              type="number"
                              step="0.5"
                              min="0.1"
                              value={rlDraftRps}
                              onChange={(e) => setRlDraftRps(e.target.value)}
                              className="w-full bg-slate-900 border border-slate-700 rounded px-2 py-1 text-white font-mono"
                            />
                          </div>
                          <div>
                            <span className="text-[10px] text-slate-400">버스트(Burst)</span>
                            <input
                              type="number"
                              min="1"
                              value={rlDraftBurst}
                              onChange={(e) => setRlDraftBurst(e.target.value)}
                              className="w-full bg-slate-900 border border-slate-700 rounded px-2 py-1 text-white font-mono"
                            />
                          </div>
                          <div>
                            <span className="text-[10px] text-slate-400">기준 키</span>
                            <select
                              value={rlDraftKey}
                              onChange={(e) => setRlDraftKey(e.target.value)}
                              className="w-full bg-slate-900 border border-slate-700 rounded px-2 py-1 text-white font-mono"
                            >
                              <option value="global">global</option>
                              <option value="client_ip">client_ip</option>
                            </select>
                          </div>
                        </div>
                        <button
                          type="button"
                          disabled={!!actionBusyId}
                          onClick={() => handleUpdateRateLimit(detail.id)}
                          className="w-full py-1.5 rounded-lg bg-rose-600/25 hover:bg-rose-600/40 border border-rose-500/40 text-rose-200 font-semibold cursor-pointer"
                        >
                          Rate Limit 정책 적용 (429 차단 누적: {detail.rate_limited_requests ?? 0}건)
                        </button>
                      </div>
                    </div>

                    <div>
                      <h4 className="text-xs font-semibold text-slate-300 mb-2">
                        응답 지연시간 추이 (ms) — PostgreSQL 시계열 로그
                      </h4>
                      <div className="h-48 bg-slate-950/60 border border-slate-800 rounded-xl p-2">
                        {chartData.length === 0 ? (
                          <div className="h-full flex items-center justify-center text-xs text-slate-500">
                            헬스체크 시계열 데이터가 수집 중입니다...
                          </div>
                        ) : (
                          <ResponsiveContainer width="100%" height="100%">
                            <AreaChart data={chartData}>
                              <defs>
                                <linearGradient id="latGrad" x1="0" y1="0" x2="0" y2="1">
                                  <stop offset="5%" stopColor="#6366f1" stopOpacity={0.5} />
                                  <stop offset="95%" stopColor="#6366f1" stopOpacity={0} />
                                </linearGradient>
                              </defs>
                              <CartesianGrid strokeDasharray="3 3" stroke="#1e293b" />
                              <XAxis dataKey="time" tick={{ fontSize: 10, fill: "#94a3b8" }} />
                              <YAxis tick={{ fontSize: 10, fill: "#94a3b8" }} />
                              <Tooltip
                                contentStyle={{
                                  backgroundColor: "#0f172a",
                                  borderColor: "#334155",
                                  fontSize: "12px",
                                }}
                              />
                              <Area
                                type="monotone"
                                dataKey="latency"
                                name="지연시간(ms)"
                                stroke="#818cf8"
                                fillOpacity={1}
                                fill="url(#latGrad)"
                              />
                            </AreaChart>
                          </ResponsiveContainer>
                        )}
                      </div>
                    </div>
                  </>
                )}

                {activeTab === "tester" && (
                  <form onSubmit={handleInvokeTest} className="space-y-3">
                    <div className="text-xs text-slate-400">
                      게이트웨이(<code className="text-cyan-300">{detail.gateway_url}</code>)를 통해 서빙 중인 API를 즉시 호출합니다.
                    </div>
                    <div className="flex gap-2">
                      <select
                        value={testMethod}
                        onChange={(e) => setTestMethod(e.target.value)}
                        className="bg-slate-950 border border-slate-700 rounded-lg px-2.5 py-1.5 text-xs font-semibold text-white"
                      >
                        {["GET", "POST", "PUT", "PATCH", "DELETE"].map((m) => (
                          <option key={m} value={m}>
                            {m}
                          </option>
                        ))}
                      </select>
                      <input
                        type="text"
                        value={testPath}
                        onChange={(e) => setTestPath(e.target.value)}
                        placeholder="/ 또는 /weather, /orders, /inventory"
                        className="flex-1 bg-slate-950 border border-slate-700 rounded-lg px-3 py-1.5 text-xs font-mono text-white"
                      />
                      <button
                        type="submit"
                        disabled={testBusy}
                        className="flex items-center gap-1 px-3 py-1.5 rounded-lg bg-indigo-600 hover:bg-indigo-500 text-xs font-semibold text-white cursor-pointer disabled:opacity-50"
                      >
                        <Send className="w-3.5 h-3.5" />
                        호출
                      </button>
                    </div>

                    {["POST", "PUT", "PATCH"].includes(testMethod) && (
                      <textarea
                        rows={4}
                        value={testBody}
                        onChange={(e) => setTestBody(e.target.value)}
                        className="w-full bg-slate-950 border border-slate-700 rounded-lg p-2.5 text-xs font-mono text-slate-200"
                        placeholder="JSON Request Body"
                      />
                    )}

                    {testResult && (
                      <div className="space-y-2 pt-2">
                        <div className="flex items-center justify-between text-xs">
                          <span className="font-semibold text-emerald-400">
                            HTTP {testResult.status_code} (v{testResult.active_version})
                          </span>
                          <span className="text-slate-400">{testResult.latency_ms} ms</span>
                        </div>
                        <pre className="bg-slate-950 border border-slate-800 rounded-xl p-3 text-xs font-mono text-cyan-200 overflow-x-auto max-h-64">
                          {typeof testResult.body === "string"
                            ? testResult.body
                            : JSON.stringify(testResult.body, null, 2)}
                        </pre>
                      </div>
                    )}
                  </form>
                )}

                {activeTab === "history" && (
                  <div className="space-y-2.5">
                    <div className="text-xs text-slate-400">
                      무중단 파일 교체(Blue-Green) 버전 이력 (PostgreSQL 기록)
                    </div>
                    {detail.deployments?.map((dep) => (
                      <div
                        key={dep.id}
                        className="bg-slate-950/70 border border-slate-800 rounded-xl p-3 text-xs flex items-center justify-between"
                      >
                        <div>
                          <div className="flex items-center gap-2">
                            <span className="font-mono font-bold text-indigo-300">
                              v{dep.version}
                            </span>
                            <span className="text-slate-200 font-medium">{dep.filename}</span>
                            <span
                              className={`px-2 py-0.5 rounded text-[10px] font-semibold ${
                                dep.status === "ACTIVE"
                                  ? "bg-emerald-500/20 text-emerald-300"
                                  : dep.status === "REPLACED"
                                  ? "bg-slate-800 text-slate-400"
                                  : dep.status === "FAILED"
                                  ? "bg-rose-500/20 text-rose-300"
                                  : "bg-slate-800 text-slate-300"
                              }`}
                            >
                              {dep.status}
                            </span>
                          </div>
                          <div className="text-slate-500 mt-1">
                            {new Date(dep.created_at).toLocaleString("ko-KR")}
                            {dep.port ? ` • Port ${dep.port}` : ""}
                          </div>
                        </div>
                      </div>
                    ))}
                  </div>
                )}

                {activeTab === "logs" && (
                  <div className="space-y-3">
                    {logs?.build_log && (
                      <div>
                        <div className="text-xs font-semibold text-slate-300 mb-1 flex items-center gap-1.5">
                          <HardDrive className="w-3.5 h-3.5 text-amber-400" />
                          빌드 & 컴파일 로그 (v{logs.active_version})
                        </div>
                        <pre className="bg-slate-950 border border-slate-800 rounded-xl p-3 text-[11px] font-mono text-amber-200/90 overflow-x-auto whitespace-pre-wrap max-h-36">
                          {logs.build_log}
                        </pre>
                      </div>
                    )}
                    <div>
                      <div className="text-xs font-semibold text-slate-300 mb-1 flex items-center gap-1.5">
                        <Terminal className="w-3.5 h-3.5 text-emerald-400" />
                        런타임 프로세스 출력 (stdout / stderr)
                      </div>
                      <pre className="bg-slate-950 border border-slate-800 rounded-xl p-3 text-[11px] font-mono text-slate-300 overflow-x-auto whitespace-pre-wrap max-h-64">
                        {logs?.runtime_log || "출력된 런타임 로그가 없습니다."}
                      </pre>
                    </div>
                  </div>
                )}
              </div>
            </aside>
          )}
        </section>
      </main>

      {/* Modal 1: Create & Upload New API Service */}
      {showCreateModal && (
        <div className="fixed inset-0 z-50 bg-black/70 backdrop-blur-sm flex items-center justify-center p-4">
          <div className="bg-slate-900 border border-slate-700 rounded-2xl max-w-lg w-full overflow-hidden shadow-2xl">
            <div className="px-6 py-4 border-b border-slate-800 flex items-center justify-between">
              <h3 className="text-base font-bold text-white flex items-center gap-2">
                <Upload className="w-4 h-4 text-indigo-400" />
                신규 API 소스코드 업로드 및 서빙
              </h3>
              <button
                onClick={() => setShowCreateModal(false)}
                className="text-slate-400 hover:text-white cursor-pointer"
              >
                <X className="w-5 h-5" />
              </button>
            </div>

            <form onSubmit={handleCreateSubmit} className="p-6 space-y-4 text-xs">
              {/* Quick Sample Fill */}
              <div className="bg-slate-950/80 border border-slate-800 rounded-xl p-3 space-y-2">
                <div className="text-slate-400 font-medium">
                  빠른 테스트용 샘플 코드 불러오기 (선택):
                </div>
                <div className="flex flex-wrap gap-2">
                  {[
                    { key: "python_v1", label: "Python 샘플 (v1)" },
                    { key: "nodejs_v1", label: "Node.js 샘플 (v1)" },
                    { key: "java_v1", label: "Java 샘플 (v1)" },
                  ].map((s) => (
                    <button
                      type="button"
                      key={s.key}
                      onClick={() => preloadSampleIntoFile(s.key)}
                      className="px-2.5 py-1 rounded-lg bg-slate-800 hover:bg-slate-700 text-cyan-300 border border-slate-700 font-medium cursor-pointer"
                    >
                      {s.label}
                    </button>
                  ))}
                </div>
              </div>

              <div className="grid grid-cols-3 gap-2">
                {["python", "nodejs", "java"].map((rt) => (
                  <button
                    type="button"
                    key={rt}
                    onClick={() => setFormRuntime(rt)}
                    className={`py-2 rounded-xl border font-semibold transition cursor-pointer ${
                      formRuntime === rt
                        ? "bg-indigo-600/25 border-indigo-500 text-white"
                        : "bg-slate-950 border-slate-800 text-slate-400"
                    }`}
                  >
                    {RUNTIME_META[rt].label}
                  </button>
                ))}
              </div>

              <div className="grid grid-cols-2 gap-3">
                <div>
                  <label className="block text-slate-300 mb-1 font-medium">서비스 이름 *</label>
                  <input
                    required
                    type="text"
                    value={formName}
                    onChange={(e) => setFormName(e.target.value)}
                    placeholder="예: Order Node API"
                    className="w-full bg-slate-950 border border-slate-700 rounded-lg px-3 py-2 text-white"
                  />
                </div>
                <div>
                  <label className="block text-slate-300 mb-1 font-medium">
                    게이트웨이 슬러그 (선택)
                  </label>
                  <input
                    type="text"
                    value={formSlug}
                    onChange={(e) => setFormSlug(e.target.value)}
                    placeholder="예: order-api"
                    className="w-full bg-slate-950 border border-slate-700 rounded-lg px-3 py-2 font-mono text-white"
                  />
                </div>
              </div>

              <div className="grid grid-cols-2 gap-3">
                <div>
                  <label className="block text-slate-300 mb-1 font-medium">헬스체크 경로</label>
                  <input
                    type="text"
                    value={formHealthPath}
                    onChange={(e) => setFormHealthPath(e.target.value)}
                    placeholder="/health 또는 /"
                    className="w-full bg-slate-950 border border-slate-700 rounded-lg px-3 py-2 font-mono text-white"
                  />
                </div>
                <div>
                  <label className="block text-slate-300 mb-1 font-medium">
                    엔트리포인트 (ZIP 업로드 시)
                  </label>
                  <input
                    type="text"
                    value={formEntrypoint}
                    onChange={(e) => setFormEntrypoint(e.target.value)}
                    placeholder="자동 감지 (예: main.py)"
                    className="w-full bg-slate-950 border border-slate-700 rounded-lg px-3 py-2 font-mono text-white"
                  />
                </div>
              </div>

              <div>
                <label className="block text-slate-300 mb-1 font-medium">
                  소스코드 파일 업로드 ({RUNTIME_META[formRuntime].extHint}) *
                </label>
                <input
                  type="file"
                  accept=".py,.js,.mjs,.cjs,.java,.jar,.zip"
                  onChange={(e) => setFormFile(e.target.files?.[0] || null)}
                  className="w-full bg-slate-950 border border-slate-700 rounded-lg px-3 py-2 text-slate-300 file:mr-3 file:px-3 file:py-1 file:rounded-md file:border-0 file:bg-indigo-600 file:text-white file:font-medium"
                />
                {formFile && (
                  <div className="mt-1 text-emerald-400">
                    선택된 파일: {formFile.name} ({formFile.size} bytes)
                  </div>
                )}
              </div>

              <div className="grid grid-cols-2 gap-3">
                <div>
                  <label className="block text-slate-300 mb-1 font-medium">격리 Pod 수 (Replicas)</label>
                  <input
                    type="number"
                    min="1"
                    max="16"
                    value={formReplicas}
                    onChange={(e) => setFormReplicas(Number(e.target.value) || 1)}
                    className="w-full bg-slate-950 border border-slate-700 rounded-lg px-3 py-2 font-mono text-white"
                  />
                </div>
                <div>
                  <label className="block text-slate-300 mb-1 font-medium">로드밸런서 전략</label>
                  <select
                    value={formLbStrategy}
                    onChange={(e) => setFormLbStrategy(e.target.value)}
                    className="w-full bg-slate-950 border border-slate-700 rounded-lg px-3 py-2 font-mono text-white"
                  >
                    <option value="round_robin">round_robin</option>
                    <option value="least_connections">least_connections</option>
                    <option value="random">random</option>
                    <option value="ip_hash">ip_hash</option>
                  </select>
                </div>
              </div>

              <div>
                <label className="block text-slate-300 mb-1 font-medium">설명</label>
                <input
                  type="text"
                  value={formDesc}
                  onChange={(e) => setFormDesc(e.target.value)}
                  placeholder="서비스 역할 및 주요 엔드포인트 메모"
                  className="w-full bg-slate-950 border border-slate-700 rounded-lg px-3 py-2 text-white"
                />
              </div>

              <div className="flex justify-end gap-2 pt-2">
                <button
                  type="button"
                  onClick={() => setShowCreateModal(false)}
                  className="px-4 py-2 rounded-xl bg-slate-800 text-slate-300 hover:bg-slate-700 cursor-pointer"
                >
                  취소
                </button>
                <button
                  type="submit"
                  disabled={submitting}
                  className="px-5 py-2 rounded-xl bg-indigo-600 hover:bg-indigo-500 font-semibold text-white cursor-pointer disabled:opacity-50"
                >
                  {submitting ? "빌드 및 서빙 기동 중..." : "업로드 및 서빙 시작"}
                </button>
              </div>
            </form>
          </div>
        </div>
      )}

      {/* Modal 2: Zero-Downtime Hot-Swap Upload */}
      {hotSwapTarget && (
        <div className="fixed inset-0 z-50 bg-black/70 backdrop-blur-sm flex items-center justify-center p-4">
          <div className="bg-slate-900 border border-indigo-500/50 rounded-2xl max-w-lg w-full overflow-hidden shadow-2xl">
            <div className="px-6 py-4 border-b border-slate-800 flex items-center justify-between">
              <h3 className="text-base font-bold text-white flex items-center gap-2">
                <ArrowUpCircle className="w-5 h-5 text-indigo-400" />
                무중단 소스코드 교체 (Blue-Green Hot-Swap)
              </h3>
              <button
                onClick={() => setHotSwapTarget(null)}
                className="text-slate-400 hover:text-white cursor-pointer"
              >
                <X className="w-5 h-5" />
              </button>
            </div>

            <form onSubmit={handleHotSwapSubmit} className="p-6 space-y-4 text-xs">
              <div className="bg-indigo-950/40 border border-indigo-500/30 rounded-xl p-3.5 text-indigo-200 leading-relaxed">
                현재 실행 중인 <strong>{hotSwapTarget.name}</strong> (
                <code className="text-cyan-300">v{hotSwapTarget.active_version}</code>, 포트{" "}
                {hotSwapTarget.active_port || "-"}) 서비스를 중단하지 않고 백그라운드에서 새 버전을 컴파일·기동·헬스체크한 뒤 게이트웨이 트래픽을 원자적으로 전환합니다.
              </div>

              {/* One-Click V2 Sample Hot-Swap */}
              <div className="bg-slate-950/80 border border-slate-800 rounded-xl p-3 flex items-center justify-between gap-2">
                <div>
                  <div className="font-semibold text-cyan-300">
                    내장 v2 샘플로 즉시 무중단 교체 테스트
                  </div>
                  <div className="text-slate-400 mt-0.5">
                    {RUNTIME_META[hotSwapTarget.runtime]?.label} v2.0.0-HOTSWAP 코드로 즉시 교체합니다.
                  </div>
                </div>
                <button
                  type="button"
                  disabled={submitting}
                  onClick={() => handleHotSwapWithV2Sample(hotSwapTarget)}
                  className="px-3 py-2 rounded-lg bg-cyan-600/25 hover:bg-cyan-600/40 border border-cyan-500/40 text-cyan-200 font-semibold whitespace-nowrap cursor-pointer disabled:opacity-50"
                >
                  v2 샘플 즉시 적용
                </button>
              </div>

              <div>
                <label className="block text-slate-300 mb-1 font-medium">
                  직접 새 버전 소스코드 파일 선택 ({RUNTIME_META[hotSwapTarget.runtime]?.extHint})
                </label>
                <input
                  type="file"
                  accept=".py,.js,.mjs,.cjs,.java,.jar,.zip"
                  onChange={(e) => setSwapFile(e.target.files?.[0] || null)}
                  className="w-full bg-slate-950 border border-slate-700 rounded-lg px-3 py-2 text-slate-300 file:mr-3 file:px-3 file:py-1 file:rounded-md file:border-0 file:bg-indigo-600 file:text-white"
                />
              </div>

              <div>
                <label className="block text-slate-300 mb-1 font-medium">
                  엔트리포인트 변경 시 입력 (선택)
                </label>
                <input
                  type="text"
                  value={swapEntrypoint}
                  onChange={(e) => setSwapEntrypoint(e.target.value)}
                  placeholder={`현재: ${hotSwapTarget.entrypoint}`}
                  className="w-full bg-slate-950 border border-slate-700 rounded-lg px-3 py-2 font-mono text-white"
                />
              </div>

              <div className="flex justify-end gap-2 pt-2">
                <button
                  type="button"
                  onClick={() => setHotSwapTarget(null)}
                  className="px-4 py-2 rounded-xl bg-slate-800 text-slate-300 hover:bg-slate-700 cursor-pointer"
                >
                  취소
                </button>
                <button
                  type="submit"
                  disabled={submitting || !swapFile}
                  className="px-5 py-2 rounded-xl bg-indigo-600 hover:bg-indigo-500 font-semibold text-white cursor-pointer disabled:opacity-50"
                >
                  {submitting ? "무중단 빌드 & 트래픽 전환 중..." : "무중단 교체 실행"}
                </button>
              </div>
            </form>
          </div>
        </div>
      )}
    </div>
  );
}
