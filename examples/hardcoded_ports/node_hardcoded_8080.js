// Node.js service with a HARDCODED port 8080 (already used on this host)
const http = require("node:http");
const VERSION = "1.0.0";

http
  .createServer((req, res) => {
    const body = JSON.stringify(
      req.url === "/health"
        ? { status: "UP", version: VERSION }
        : { service: "hardcoded-node", hardcoded_port: 8080, version: VERSION }
    );
    res.writeHead(200, { "Content-Type": "application/json" });
    res.end(body);
  })
  .listen(8080, "127.0.0.1", () => console.log("listening (source says 8080)"));
