const http = require("node:http");
const { URL } = require("node:url");

const PORT = Number(process.env.PORT || 3000);
const orders = [
  { id: 101, item: "Mechanical Keyboard", qty: 1, price: 145000, currency: "KRW" },
  { id: 102, item: "4K Monitor", qty: 2, price: 420000, currency: "KRW" },
  { id: 103, item: "USB-C Dock (v2 Hot-Swap Bonus)", qty: 1, price: 89000, currency: "KRW" },
];

function sendJson(res, status, payload) {
  const body = JSON.stringify(payload, null, 2);
  res.writeHead(status, {
    "Content-Type": "application/json; charset=utf-8",
    "Content-Length": Buffer.byteLength(body),
  });
  res.end(body);
}

const server = http.createServer((req, res) => {
  const parsed = new URL(req.url, `http://127.0.0.1:${PORT}`);
  const path = parsed.pathname;

  if (req.method === "GET" && path === "/") {
    return sendJson(res, 200, {
      service: "nodejs-order-api",
      language: "Node.js (" + process.version + ")",
      version: "2.0.0-HOTSWAP",
      port: PORT,
      message: "무중단 블루-그린 배포 완료! Node.js 주문 API v2로 실시간 교체되었습니다.",
      endpoints: ["GET /", "GET /health", "GET /orders", "POST /orders"],
    });
  }

  if (req.method === "GET" && path === "/health") {
    return sendJson(res, 200, {
      status: "UP",
      version: "2.0.0-HOTSWAP",
      uptimeSec: Math.round(process.uptime()),
      timestamp: new Date().toISOString(),
    });
  }

  if (req.method === "GET" && path === "/orders") {
    const totalAmount = orders.reduce((acc, cur) => acc + cur.qty * cur.price, 0);
    return sendJson(res, 200, {
      version: "2.0.0-HOTSWAP",
      count: orders.length,
      totalAmountKRW: totalAmount,
      orders,
    });
  }

  if (req.method === "POST" && path === "/orders") {
    let raw = "";
    req.on("data", (chunk) => (raw += chunk));
    req.on("end", () => {
      try {
        const body = raw ? JSON.parse(raw) : {};
        const created = {
          id: 100 + orders.length + 1,
          item: body.item || "New Product",
          qty: Number(body.qty || 1),
          price: Number(body.price || 10000),
          currency: "KRW",
        };
        orders.push(created);
        return sendJson(res, 201, { version: "2.0.0-HOTSWAP", created });
      } catch (err) {
        return sendJson(res, 400, { error: "Invalid JSON body" });
      }
    });
    return;
  }

  return sendJson(res, 404, { error: "Not Found", path });
});

server.listen(PORT, "127.0.0.1", () => {
  console.log(`[Node.js v2] Listening on http://127.0.0.1:${PORT}`);
});
