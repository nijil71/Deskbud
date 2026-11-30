// Renders the installer's artwork from the app icon (src-tauri/icons/source.svg):
//   src-tauri/icons/installer-sidebar.bmp  164×314  welcome + finish pages
//   src-tauri/icons/installer-header.bmp   150×57   top of the other pages
//   src-tauri/icons/wix-dialog.bmp         493×312  MSI welcome/finish (art on the left)
//   src-tauri/icons/wix-banner.bmp         493×58   MSI page banner
// NSIS and WiX need 24-bit BMPs at these exact sizes. Drawn in headless Edge (crisp vector text and art),
// then converted with .NET. Re-run after changing the icon:  node scripts/installer-art.mjs
import { spawn, execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const ICONS = resolve("src-tauri/icons");
const EDGE = ["C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe", "C:/Program Files/Microsoft/Edge/Application/msedge.exe"].find(existsSync);
if (!EDGE) { console.error("Microsoft Edge not found"); process.exit(1); }

// the face from the app icon, without its rounded-square background
const face = readFileSync(join(ICONS, "source.svg"), "utf8").replace(/<rect width="512" height="512"[^>]*\/>/, "");
const svg = (size) => face.replace("<svg ", `<svg width="${size}" height="${size}" `);

const PAPER = "#f4f1ea", INK = "#141111", MUTED = "#6b6560";
const font = `'Segoe UI Variable Display', 'Segoe UI', system-ui, sans-serif`; // single quotes: it goes inside style="…"

const pages = {
  "installer-sidebar": {
    w: 164, h: 314,
    html: `<div style="width:164px;height:314px;background:${PAPER};display:flex;flex-direction:column;align-items:center;font-family:${font};color:${INK};position:relative;overflow:hidden">
      <div style="margin-top:46px">${svg(124)}</div>
      <div style="font-size:26px;font-weight:700;letter-spacing:-.5px;margin-top:6px">Deskbud</div>
      <div style="font-size:11.5px;line-height:1.35;color:${MUTED};text-align:center;margin-top:6px;padding:0 14px">A hand-drawn little buddy<br>for your Windows taskbar</div>
      <svg width="164" height="40" style="position:absolute;bottom:0;left:0"><path d="M0 22 C30 18 60 25 90 21 S140 18 164 22" stroke="${INK}" stroke-width="2.4" fill="none" stroke-linecap="round"/></svg>
    </div>`,
  },
  // MSI (WiX): welcome/finish dialog shows its text over the right part, so the art stays on the left
  "wix-dialog": {
    w: 493, h: 312,
    html: `<div style="width:493px;height:312px;background:#fff;display:flex;font-family:${font};color:${INK}">
      <div style="width:164px;height:312px;background:${PAPER};display:flex;flex-direction:column;align-items:center;position:relative;overflow:hidden">
        <div style="margin-top:52px">${svg(112)}</div>
        <div style="font-size:24px;font-weight:700;letter-spacing:-.5px;margin-top:6px">Deskbud</div>
        <svg width="164" height="40" style="position:absolute;bottom:0;left:0"><path d="M0 22 C30 18 60 25 90 21 S140 18 164 22" stroke="${INK}" stroke-width="2.4" fill="none" stroke-linecap="round"/></svg>
      </div>
    </div>`,
  },
  // MSI top banner: WiX writes the page title on the left, so the mark sits on the right
  "wix-banner": {
    w: 493, h: 58,
    html: `<div style="width:493px;height:58px;background:#fff;display:flex;align-items:center;justify-content:flex-end;padding-right:12px;box-sizing:border-box">${svg(44)}</div>`,
  },
  "installer-header": {
    w: 150, h: 57,
    html: `<div style="width:150px;height:57px;background:#fff;display:flex;align-items:center;justify-content:flex-end;gap:7px;padding-right:10px;box-sizing:border-box;font-family:${font};color:${INK}">
      <div style="font-size:17px;font-weight:700;letter-spacing:-.3px">Deskbud</div>
      <div style="display:flex">${svg(42)}</div>
    </div>`,
  },
};

const profile = mkdtempSync(join(tmpdir(), "deskbud-art-"));
const port = 9800 + Math.floor(Math.random() * 150);
const edge = spawn(EDGE, ["--headless=new", `--remote-debugging-port=${port}`, `--user-data-dir=${profile}`, "--no-first-run", "--hide-scrollbars", "about:blank"], { stdio: "ignore" });

try {
  let ws;
  for (let i = 0; i < 100 && !ws; i++) {
    await new Promise((r) => setTimeout(r, 150));
    try { ws = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((p) => p.type === "page")?.webSocketDebuggerUrl; } catch {}
  }
  if (!ws) throw new Error("couldn't connect to headless Edge");
  const sock = new WebSocket(ws);
  await new Promise((r, j) => { sock.onopen = r; sock.onerror = j; });
  let id = 0;
  const send = (method, params = {}) => new Promise((res) => {
    const my = ++id;
    sock.addEventListener("message", function h(ev) { const m = JSON.parse(ev.data); if (m.id === my) { sock.removeEventListener("message", h); res(m.result); } });
    sock.send(JSON.stringify({ id: my, method, params }));
  });
  await send("Page.enable");
  for (const [name, p] of Object.entries(pages)) {
    await send("Emulation.setDeviceMetricsOverride", { width: p.w, height: p.h, deviceScaleFactor: 1, mobile: false });
    const doc = `<!doctype html><meta charset="utf-8"><body style="margin:0">${p.html}</body>`;
    await send("Page.navigate", { url: "data:text/html;base64," + Buffer.from(doc).toString("base64") });
    await new Promise((r) => setTimeout(r, 600)); // fonts and layout
    const shot = await send("Page.captureScreenshot", { format: "png", clip: { x: 0, y: 0, width: p.w, height: p.h, scale: 1 } });
    const png = join(profile, `${name}.png`), bmp = join(ICONS, `${name}.bmp`);
    writeFileSync(png, Buffer.from(shot.data, "base64"));
    // 24-bit BMP (NSIS doesn't read alpha or PNG)
    execFileSync("powershell", ["-NoProfile", "-Command",
      `Add-Type -AssemblyName System.Drawing; $s=[System.Drawing.Image]::FromFile('${png}'); $b=New-Object System.Drawing.Bitmap ${p.w},${p.h},([System.Drawing.Imaging.PixelFormat]::Format24bppRgb); $g=[System.Drawing.Graphics]::FromImage($b); $g.DrawImage($s,0,0,${p.w},${p.h}); $b.Save('${bmp}',[System.Drawing.Imaging.ImageFormat]::Bmp); $g.Dispose(); $b.Dispose(); $s.Dispose()`]);
    console.log(`✓ ${name}.bmp (${p.w}×${p.h})`);
  }
  sock.close();
} finally {
  try { execFileSync("taskkill", ["/PID", String(edge.pid), "/T", "/F"], { stdio: "ignore" }); } catch {}
  const ps = `Get-CimInstance Win32_Process -Filter "Name='msedge.exe'" | Where-Object { $_.CommandLine -like '*${profile}*' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }`;
  try { execFileSync("powershell", ["-NoProfile", "-Command", ps], { stdio: "ignore" }); } catch {}
  await new Promise((r) => setTimeout(r, 800));
  try { rmSync(profile, { recursive: true, force: true }); } catch {}
}
