const express = require("express");

const app = express();
const PORT = Number(process.env.PORT || 3000);

app.use(express.json());

app.get("/health", (_req, res) => {
  res.json({
    status: "UP",
    runtime: "nodejs-express",
    port: PORT,
  });
});

app.get("/", (_req, res) => {
  res.json({
    service: "nodejs-with-deps",
    framework: "express",
    message: "Hello from Node.js Pod with npm dependencies!",
  });
});

app.post("/echo", (req, res) => {
  res.json({
    received: req.body || {},
    pid: process.pid,
  });
});

app.listen(PORT, "0.0.0.0", () => {
  console.log(`Express sample listening on port ${PORT}`);
});
