const express = require("express");

const app = express();
const PORT = Number(process.env.PORT || 3000);

app.get("/health", (_req, res) => {
  res.json({ status: "UP", mode: "offline-bundled-node_modules", port: PORT });
});

app.get("/", (_req, res) => {
  res.json({
    service: "nodejs-offline",
    framework: "express",
    message: "Bundled node_modules included (no npm install required)",
  });
});

app.listen(PORT, "0.0.0.0", () => {
  console.log(`Offline Express sample listening on port ${PORT}`);
});
