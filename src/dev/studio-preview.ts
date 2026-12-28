// Dev-only demo captures for Capture Studio screenshots. Not part of the app build.
import type { CaptureMeta, OcrWord } from "../services/capture";

function canvasPng(w: number, h: number, paint: (ctx: CanvasRenderingContext2D) => void): string {
  const c = document.createElement("canvas");
  c.width = w;
  c.height = h;
  paint(c.getContext("2d")!);
  return c.toDataURL("image/png");
}

function codeShot(): string {
  return canvasPng(960, 560, (ctx) => {
    ctx.fillStyle = "#1e1e1e";
    ctx.fillRect(0, 0, 960, 560);
    ctx.fillStyle = "#252526";
    ctx.fillRect(0, 0, 220, 560);
    ctx.fillStyle = "#2d2d2d";
    ctx.fillRect(220, 0, 740, 36);
    ctx.fillStyle = "#cccccc";
    ctx.font = "13px Segoe UI, sans-serif";
    ctx.fillText("capture.ts — Deskbud", 236, 23);
    ctx.fillStyle = "#858585";
    ctx.font = "12px Consolas, monospace";
    ["src", "  studio", "    draw.ts", "    studio.ts", "  services", "    capture.ts", "tests", "  capture.test.ts"].forEach((t, i) => {
      ctx.fillStyle = t.includes("capture.ts") ? "#ffffff" : "#9d9d9d";
      ctx.fillText(t, 16, 28 + i * 22);
    });
    const lines = [
      ["#6a9955", "// Recent captures: smart names, ring buffer, OCR boxes"],
      ["#c586c0", "export function ", "#dcdcaa", "smartName", "#d4d4d4", "(opts) {"],
      ["#d4d4d4", "  const d = opts.at ?? new Date();"],
      ["#d4d4d4", "  const slug = ", "#dcdcaa", "slugApp", "#d4d4d4", "(opts.app ?? \"\");"],
      ["#ce9178", "  return `deskbud-${stamp}-${slug}-${hm}.png`;"],
      ["#d4d4d4", "}"],
      ["", ""],
      ["#c586c0", "export function ", "#dcdcaa", "findSecrets", "#d4d4d4", "(text) {"],
      ["#d4d4d4", "  scan(JWT, \"jwt\");"],
      ["#d4d4d4", "  scan(EMAIL, \"email\");"],
      ["#d4d4d4", "  scan(PREFIXED, \"key\");"],
      ["#d4d4d4", "  return hits;"],
      ["#d4d4d4", "}"],
      ["", ""],
      ["#c586c0", "export function ", "#dcdcaa", "layoutShot", "#d4d4d4", "(imgW, imgH, pad) {"],
      ["#d4d4d4", "  const p = PAD_PX[pad];"],
      ["#d4d4d4", "  return { canvasW: imgW + p * 2, canvasH: imgH + p * 2 };"],
      ["#d4d4d4", "}"],
    ];
    ctx.font = "14px Consolas, monospace";
    lines.forEach((parts, i) => {
      let x = 248;
      const y = 68 + i * 24;
      ctx.fillStyle = "#858585";
      ctx.fillText(String(i + 1).padStart(2, " "), 228, y);
      for (let p = 0; p < parts.length; p += 2) {
        ctx.fillStyle = parts[p] || "#d4d4d4";
        const t = parts[p + 1] ?? "";
        ctx.fillText(t, x, y);
        x += ctx.measureText(t).width;
      }
    });
  });
}

function envShot(): string {
  return canvasPng(880, 420, (ctx) => {
    ctx.fillStyle = "#0c0c0c";
    ctx.fillRect(0, 0, 880, 420);
    ctx.fillStyle = "#1a1a1a";
    ctx.fillRect(0, 0, 880, 32);
    ctx.fillStyle = "#d0d0d0";
    ctx.font = "13px Segoe UI, sans-serif";
    ctx.fillText("Windows PowerShell", 12, 21);
    ctx.font = "16px Consolas, monospace";
    const rows = [
      ["#6a9955", "PS C:\\work\\deskbud> ", "#d4d4d4", "Get-Content .env"],
      ["#d4d4d4", "APP_NAME=deskbud"],
      ["#f0d0a0", "OPENAI_API_KEY=sk-demoDeskbudPreviewKey0123456789"],
      ["#f0d0a0", "SUPPORT_EMAIL=hello@deskbud.app"],
      ["#d4d4d4", "PORT=1420"],
      ["#d4d4d4", "NODE_ENV=development"],
      ["#6a9955", "PS C:\\work\\deskbud> ", "#d4d4d4", "_"],
    ];
    rows.forEach((parts, i) => {
      let x = 16;
      const y = 64 + i * 28;
      for (let p = 0; p < parts.length; p += 2) {
        ctx.fillStyle = parts[p];
        const t = parts[p + 1] ?? "";
        ctx.fillText(t, x, y);
        x += ctx.measureText(t).width;
      }
    });
  });
}

function notesShot(): string {
  return canvasPng(720, 480, (ctx) => {
    ctx.fillStyle = "#fffdf8";
    ctx.fillRect(0, 0, 720, 480);
    ctx.fillStyle = "#1d1a1a";
    ctx.font = "700 22px Segoe UI, sans-serif";
    ctx.fillText("Standup notes", 28, 48);
    ctx.font = "15px Segoe UI, sans-serif";
    ctx.fillStyle = "#6b6560";
    ["Yesterday: Capture Studio tray", "Today: backdrop presets + OCR redact", "Blocked: none"].forEach((t, i) => ctx.fillText(t, 28, 92 + i * 28));
  });
}

function browserShot(): string {
  return canvasPng(900, 520, (ctx) => {
    ctx.fillStyle = "#f7f3ec";
    ctx.fillRect(0, 0, 900, 520);
    ctx.fillStyle = "#fffdf8";
    ctx.fillRect(24, 24, 852, 472);
    ctx.fillStyle = "#1d1a1a";
    ctx.font = "700 26px Segoe UI, sans-serif";
    ctx.fillText("Deskbud", 48, 72);
    ctx.font = "15px Segoe UI, sans-serif";
    ctx.fillStyle = "#6b6560";
    ctx.fillText("A hand-drawn buddy who lives on your taskbar.", 48, 104);
  });
}

function chartShot(): string {
  return canvasPng(860, 500, (ctx) => {
    ctx.fillStyle = "#ffffff";
    ctx.fillRect(0, 0, 860, 500);
    ctx.fillStyle = "#1552c8";
    ctx.fillRect(0, 0, 180, 500);
    ctx.fillStyle = "#1d1a1a";
    ctx.font = "700 24px Segoe UI, sans-serif";
    ctx.fillText("Visitors this week", 214, 56);
    [150, 210, 180, 280, 240, 320, 260].forEach((h, i) => { ctx.fillStyle = i === 5 ? "#f2643d" : "#8fb4f5"; ctx.fillRect(220 + i * 86, 450 - h, 54, h); });
  });
}

export async function demoCaptures(): Promise<{ list: CaptureMeta[]; thumbs: Map<string, string> }> {
  const shots = [
    { id: "c1", name: "deskbud-2026-12-27-vscode-1102.png", app: "vscode", src: codeShot(), w: 960, h: 560 },
    { id: "c2", name: "deskbud-2026-12-27-terminal-1058.png", app: "terminal", src: envShot(), w: 880, h: 420 },
    { id: "c3", name: "deskbud-2026-12-27-notes-1041.png", app: "notes", src: notesShot(), w: 720, h: 480 },
    { id: "c5", name: "deskbud-2026-12-27-dashboard-1020.png", app: "dashboard", src: chartShot(), w: 860, h: 500 },
    { id: "c4", name: "deskbud-2026-12-27-chrome-1012.png", app: "chrome", src: browserShot(), w: 900, h: 520 },
  ];
  const thumbs = new Map(shots.map((s) => [s.id, s.src]));
  const list = shots.map((s, i) => ({ id: s.id, name: s.name, w: s.w, h: s.h, at: Date.now() - i * 60_000, app: s.app }));
  return { list, thumbs };
}

function word(text: string, x: number, y: number, w: number, h: number): OcrWord {
  return { text, x, y, w, h };
}

export function demoOcr(view: string): { text: string; words: OcrWord[] }[] {
  if (view !== "redact") return [];
  // Match envShot(): 880×420, Consolas 15px, rows start at y=64 with 28px leading.
  const W = 880, H = 420;
  const line = (row: number, text: string, chars: number) => {
    const y = 64 + row * 28;
    return {
      text,
      words: [word(text, 14 / W, (y - 17) / H, Math.min(0.94, (chars * 9.8 + 16) / W), 24 / H)],
    };
  };
  return [
    line(2, "OPENAI_API_KEY=sk-demoDeskbudPreviewKey0123456789", 50),
    line(3, "SUPPORT_EMAIL=hello@deskbud.app", 32),
  ];
}
