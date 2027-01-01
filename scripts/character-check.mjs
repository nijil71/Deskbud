// Real renderer and scheduler checks. The Windows CI uses Edge/WebView2's Chromium engine.
import { createServer } from "vite";
import { spawn, execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
const EDGE_PATHS = ["C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe", "C:/Program Files/Microsoft/Edge/Application/msedge.exe", "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge"];
const executable = EDGE_PATHS.find(existsSync);
if (!executable) throw new Error("Microsoft Edge not found");
const server = await createServer({ server: { port: 1437, strictPort: false }, logLevel: "error" });
await server.listen();
const profile = mkdtempSync(join(tmpdir(), "deskbud-character-check-"));
const port = 9400 + Math.floor(Math.random() * 500);
const browser = spawn(executable, ["--headless=new", `--remote-debugging-port=${port}`, `--user-data-dir=${profile}`, "--no-first-run", "--no-default-browser-check", "--window-size=1000,900", "about:blank"], { stdio: "ignore" });
const wait = (milliseconds) => new Promise((resolve) => setTimeout(resolve, milliseconds));
let socket;
try {
  let endpoint;
  for (let attempt = 0; attempt < 100 && !endpoint; attempt++) {
    await wait(100);
    try { endpoint = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((page) => page.type === "page")?.webSocketDebuggerUrl; } catch {}
  }
  if (!endpoint) throw new Error("Headless Edge did not start");
  socket = new WebSocket(endpoint);
  await new Promise((resolve, reject) => { socket.onopen = resolve; socket.onerror = reject; });
  let identifier = 0;
  const send = (method, params = {}) => new Promise((resolve, reject) => {
    const requestId = ++identifier;
    const timer = setTimeout(() => { socket.removeEventListener("message", handle); reject(new Error(`Timed out: ${method}`)); }, 15000);
    function handle(event) {
      const message = JSON.parse(event.data);
      if (message.id !== requestId) return;
      clearTimeout(timer); socket.removeEventListener("message", handle);
      if (message.error) reject(new Error(JSON.stringify(message.error))); else resolve(message.result);
    }
    socket.addEventListener("message", handle); socket.send(JSON.stringify({ id: requestId, method, params }));
  });
  const evaluate = async (expression) => {
    const result = await send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true });
    if (result.exceptionDetails) throw new Error(JSON.stringify(result.exceptionDetails));
    return result.result?.value;
  };
  const exceptions = [];
  socket.addEventListener("message", (event) => {
    const message = JSON.parse(event.data);
    if (message.method === "Runtime.exceptionThrown") exceptions.push(message.params.exceptionDetails?.exception?.description ?? message.params.exceptionDetails?.text);
  });
  await send("Runtime.enable");
  await send("Page.navigate", { url: `http://localhost:${server.config.server.port}/character-check.html` });
  let report;
  for (let attempt = 0; attempt < 450; attempt++) {
    await wait(100); report = await evaluate("window.characterCheck");
    if (report?.ready) break;
  }
  if (!report?.ready) throw new Error(`Checks did not finish: ${exceptions.join("\n")}`);
  mkdirSync("test-results/characters", { recursive: true });
  writeFileSync("test-results/characters/report.json", JSON.stringify(report, null, 2));
  const screenshot = await send("Page.captureScreenshot", { format: "png", captureBeyondViewport: true });
  writeFileSync("test-results/characters/report.png", Buffer.from(screenshot.data, "base64"));
  await evaluate("window.characterPreviewDemo()"); await wait(250);
  const preview = await send("Page.captureScreenshot", { format: "png", captureBeyondViewport: true });
  writeFileSync("test-results/characters/preview.png", Buffer.from(preview.data, "base64"));
  for (const check of report.checks) console.log(`${check.passed ? "PASS" : "FAIL"} ${check.name}${check.error ? `: ${check.error}` : ""}`);
  console.log("Sleep:", JSON.stringify(report.sleep));
  if (report.checks.some((check) => !check.passed) || exceptions.length) throw new Error(`Character regression checks failed. ${exceptions.join("\n")}`);
} finally {
  socket?.close();
  if (process.platform === "win32") {
    try { execFileSync("taskkill", ["/PID", String(browser.pid), "/T", "/F"], { stdio: "ignore" }); } catch {}
  } else browser.kill("SIGTERM");
  await server.close();
  await wait(500);
  try { rmSync(profile, { recursive: true, force: true }); } catch {}
}
