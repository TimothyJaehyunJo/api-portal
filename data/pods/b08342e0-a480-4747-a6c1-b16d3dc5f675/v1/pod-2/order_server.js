const http = require("node:http");
const PORT = Number(process.env.PORT || 3000);
const POD = process.env.POD_NAME || "pod-0";

const server = http.createServer((req, res) => {
  res.writeHead(200, { "Content-Type": "application/json; charset=utf-8" });
  if (req.url === "/health") {
    res.end(JSON.stringify({ status: "UP", version: "1.0.0", pod: POD, port: PORT }));
    return;
  }
  res.end(JSON.stringify({
    service: "nodejs-pod-order",
    version: "1.0.0",
    pod: POD,
    pod_index: Number(process.env.POD_INDEX || 0),
    port: PORT,
    path: req.url,
  }));
});

server.listen(PORT, "127.0.0.1", () => console.log(`[${POD}] Node.js listening on ${PORT}`));
