use std::path::{Path, PathBuf};

/// Ensure port virtualization hooks exist in `data/hooks` so Pods can bind hardcoded ports without collision.
pub fn ensure_hooks_ready(hooks_dir: &Path) -> (PathBuf, PathBuf, Option<PathBuf>) {
    let py_dir = hooks_dir.join("python");
    let node_dir = hooks_dir.join("node");
    let java_jar = hooks_dir.join("java").join("polyserve-port-agent.jar");

    let _ = std::fs::create_dir_all(&py_dir);
    let _ = std::fs::create_dir_all(&node_dir);

    let py_hook = py_dir.join("sitecustomize.py");
    if !py_hook.exists() {
        let _ = std::fs::write(
            &py_hook,
            r#"import os, socket, sys
_TARGET_PORT_STR = os.environ.get("POLYSERVE_FORCE_PORT") or os.environ.get("PORT")
_TARGET_PORT = int(_TARGET_PORT_STR) if (_TARGET_PORT_STR and _TARGET_PORT_STR.isdigit()) else 0
if _TARGET_PORT > 0:
    _orig_bind = socket.socket.bind
    _remapped = None
    def _polyserve_bind(self, address):
        global _remapped
        try:
            if (self.type & socket.SOCK_STREAM) == socket.SOCK_STREAM and self.family in (socket.AF_INET, getattr(socket, "AF_INET6", -1)) and isinstance(address, tuple) and len(address) >= 2:
                host, orig = address[0], address[1]
                if isinstance(orig, int) and orig > 0 and orig != _TARGET_PORT:
                    if _remapped is None or _remapped == orig:
                        _remapped = orig
                        return _orig_bind(self, (host, _TARGET_PORT) + address[2:])
        except Exception:
            pass
        return _orig_bind(self, address)
    socket.socket.bind = _polyserve_bind
"#,
        );
    }

    let node_hook = node_dir.join("polyserve_port_hook.cjs");
    if !node_hook.exists() {
        let _ = std::fs::write(
            &node_hook,
            r#""use strict";
const net = require("node:net");
const TARGET_PORT = Number(process.env.POLYSERVE_FORCE_PORT || process.env.PORT || 0);
if (TARGET_PORT > 0) {
  const origListen = net.Server.prototype.listen;
  let remapped = null;
  net.Server.prototype.listen = function (...args) {
    if (args.length > 0) {
      const first = args[0];
      if ((typeof first === "number" && first > 0) || (typeof first === "string" && /^\d+$/.test(first) && Number(first) > 0)) {
        const orig = Number(first);
        if (orig !== TARGET_PORT && (remapped === null || remapped === orig)) {
          remapped = orig;
          args[0] = TARGET_PORT;
        }
      } else if (typeof first === "object" && first !== null && "port" in first) {
        const orig = Number(first.port);
        if (orig > 0 && orig !== TARGET_PORT && (remapped === null || remapped === orig)) {
          remapped = orig;
          args[0] = { ...first, port: TARGET_PORT };
        }
      }
    }
    return origListen.apply(this, args);
  };
}
"#,
        );
    }

    let java_agent = if java_jar.exists() {
        Some(java_jar)
    } else {
        None
    };

    (py_dir, node_hook, java_agent)
}
