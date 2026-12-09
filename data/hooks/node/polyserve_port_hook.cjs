"use strict";
const net = require("node:net");

const TARGET_PORT = Number(process.env.POLYSERVE_FORCE_PORT || process.env.PORT || 0);

if (TARGET_PORT > 0) {
  const origListen = net.Server.prototype.listen;
  let remappedSourcePort = null;

  net.Server.prototype.listen = function polyservePatchedListen(...args) {
    if (args.length > 0) {
      const first = args[0];

      // Pattern 1: server.listen(3000, ...) or server.listen("3000", ...)
      if (
        (typeof first === "number" && first > 0) ||
        (typeof first === "string" && /^\d+$/.test(first) && Number(first) > 0)
      ) {
        const origPort = Number(first);
        if (origPort !== TARGET_PORT && (remappedSourcePort === null || remappedSourcePort === origPort)) {
          remappedSourcePort = origPort;
          args[0] = TARGET_PORT;
          console.log(`[PolyServe PortHook] Redirected Node.js listen port ${origPort} -> ${TARGET_PORT}`);
        }
      }
      // Pattern 2: server.listen({ port: 3000, host: ... }, cb) (Fastify / Node options object)
      else if (typeof first === "object" && first !== null && "port" in first) {
        const origPort = Number(first.port);
        if (origPort > 0 && origPort !== TARGET_PORT && (remappedSourcePort === null || remappedSourcePort === origPort)) {
          remappedSourcePort = origPort;
          args[0] = { ...first, port: TARGET_PORT };
          console.log(`[PolyServe PortHook] Redirected Node.js options.port ${origPort} -> ${TARGET_PORT}`);
        }
      }
    }
    return origListen.apply(this, args);
  };
}
