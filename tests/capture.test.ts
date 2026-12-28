import { test } from "node:test";
import assert from "node:assert/strict";
import {
  CAPTURE_LIMIT, boxesForLine, clampBox, coversForLine, dragToNorm, exportScale, findSecrets, findSecretsInLines, inflateBox, joinCovers, layoutShot,
  ringPush, ringRemove, sanitizeFileName, slugApp, smartName, unionBox,
} from "../src/services/capture.ts";
import { BACKDROPS, evenTrim, fieldOf, fillFor, huesOf, luma, toLab, toRgb, type Rgb } from "../src/studio/backdrops.ts";

const k = (prefix: string, body: string) => `${prefix}${body}`;
const BODY = "AbCdEfGhIjKlMnOpQrStUvWxYz0123456789";

test("smart names: timestamp, app slug, uniqueness, fallbacks", () => {
  const at = new Date(2026, 11, 27, 11, 2, 0);
  assert.equal(smartName({ at, app: "Code.exe" }), "deskbud-2026-12-27-code-1102.png");
  assert.equal(smartName({ at, app: "Visual Studio Code" }), "deskbud-2026-12-27-visual-studio-code-1102.png");
  assert.equal(smartName({ at, app: "" }), "deskbud-2026-12-27-screen-1102.png");
  assert.equal(smartName({ at, app: "???" }), "deskbud-2026-12-27-screen-1102.png");
  assert.equal(
    smartName({ at, app: "vscode", taken: ["deskbud-2026-12-27-vscode-1102.png"] }),
    "deskbud-2026-12-27-vscode-1102-2.png",
  );
  assert.equal(slugApp("  C:\\Program Files\\Mozilla Firefox\\firefox.EXE  "), "firefox");
  assert.equal(sanitizeFileName("Screenshot (47).png"), "Screenshot-47.png");
  assert.equal(sanitizeFileName("???"), "deskbud-capture.png");
  assert.equal(sanitizeFileName("notes"), "notes.png");
});

test("ring buffer keeps the newest captures and drops the overflow", () => {
  let items: { id: string }[] = [];
  for (let i = 0; i < CAPTURE_LIMIT + 3; i++) {
    const r = ringPush(items, { id: `c${i}` });
    items = r.items;
    if (i < CAPTURE_LIMIT) assert.equal(r.dropped.length, 0);
  }
  assert.equal(items.length, CAPTURE_LIMIT);
  assert.equal(items[0].id, `c${CAPTURE_LIMIT + 2}`);
  assert.equal(items.at(-1)?.id, "c3");
  const again = ringPush(items, { id: "c10" });
  assert.equal(again.items[0].id, "c10");
  assert.equal(again.items.filter((x) => x.id === "c10").length, 1);
  assert.equal(ringRemove(again.items, "c10").some((x) => x.id === "c10"), false);
});

test("secret detector: keys, JWTs, env values, emails, IPs, phones, URL creds", () => {
  const hits = (s: string) => findSecrets(s).map((h) => h.kind);
  assert.ok(hits(`token ${k("sk-", BODY)}`).includes("key"));
  assert.ok(hits(k("ghp_", BODY.slice(0, 36))).includes("key"));
  assert.ok(hits(k("gho_", BODY.slice(0, 36))).includes("key"));
  assert.ok(hits(`AKIA${"IOSFODNN7EXAMPLE"}`).includes("key"));
  assert.ok(hits("xoxb-123456789012-1234567890123-AbCdEfGhIjKlMnOp").includes("key"));
  assert.ok(hits("Authorization: Bearer abcdefghijklmnopqr").includes("bearer"));
  assert.ok(hits("eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U").includes("jwt"));
  assert.ok(hits("OPENAI_API_KEY=sk-not-a-real-key-value").includes("env") || hits("OPENAI_API_KEY=sk-not-a-real-key-value").includes("key"));
  assert.ok(hits("PASSWORD=hunter2secret").includes("env"));
  assert.ok(hits("mail me at nijil@example.com please").includes("email"));
  assert.ok(hits("server 192.168.1.24 ready").includes("ip"));
  assert.ok(hits("call +1 (415) 555-0134 today").includes("phone"));
  assert.ok(hits("postgres://admin:hunter2@db.local/prod").includes("url"));
});

test("secret detector: ordinary code is not treated as a secret", () => {
  const quiet = [
    "function getUserPreferencesForAccountSettings() {",
    "const tokenCount = 12;",
    "skeleton layout",
    "sk-short",
    "https://github.com/nijil71/Deskbud",
    "Meeting notes: rotate keys next week",
    "C:\\Users\\me\\Documents\\report.xlsx",
    "550e8400-e29b-41d4-a716-446655440000",
    "GET /api/v1/status 200",
    "const tokenCount = await countTokens(text);",
    "secret: null", "type Auth = { token: string }",
    "commit 9fceb02d0ae598e95dc970b74767f19372d61af8",
    "at 12:30:45 on 01-12-2026", "version 10.0.26300.1", "std::vector<int> v;", "Order 4111 1111 1111 1112",
    "Total 1,234,567.89 for 2026", "Enter your password to continue",
  ];
  for (const s of quiet) assert.equal(findSecrets(s).length, 0, s);
});

test("redaction geometry: union, inflate, clamp, drag, OCR word mapping", () => {
  const a = { x: 0.1, y: 0.2, w: 0.2, h: 0.1 };
  const b = { x: 0.25, y: 0.18, w: 0.2, h: 0.12 };
  const u = unionBox(a, b);
  assert.ok(Math.abs(u.x - 0.1) < 1e-9 && Math.abs(u.y - 0.18) < 1e-9);
  assert.ok(Math.abs(u.w - 0.35) < 1e-9 && Math.abs(u.h - 0.12) < 1e-9);
  const inf = inflateBox({ x: 0.1, y: 0.1, w: 0.2, h: 0.2 }, 0.05);
  assert.ok(Math.abs(inf.x - 0.05) < 1e-9 && Math.abs(inf.w - 0.3) < 1e-9);
  const edge = inflateBox({ x: 0, y: 0, w: 0.1, h: 0.1 }, 0.05);
  assert.equal(edge.x, 0);
  assert.equal(edge.y, 0);
  const clamped = clampBox({ x: -0.2, y: 0.9, w: 0.5, h: 0.4 });
  assert.equal(clamped.x, 0);
  assert.equal(clamped.y, 0.9);
  assert.equal(clamped.w, 0.5);
  assert.ok(Math.abs(clamped.h - 0.1) < 1e-9);

  const view = { x: 10, y: 20, w: 200, h: 100 };
  const drag = dragToNorm(30, 40, 110, 70, view);
  assert.ok(drag);
  assert.ok(Math.abs(drag!.x - 0.1) < 1e-9);
  assert.ok(Math.abs(drag!.y - 0.2) < 1e-9);
  assert.equal(dragToNorm(10, 20, 11, 21, view), null, "tiny drags ignored");

  const words = [
    { text: "API_KEY", x: 0.05, y: 0.4, w: 0.12, h: 0.04 },
    { text: "=", x: 0.18, y: 0.4, w: 0.02, h: 0.04 },
    { text: "ghp_abcdefghijklmnopqrstuvwxyz123456", x: 0.21, y: 0.4, w: 0.4, h: 0.04 },
  ];
  const line = "API_KEY = ghp_abcdefghijklmnopqrstuvwxyz123456";
  const boxes = boxesForLine(line, words);
  assert.equal(boxes.length, 1);
  assert.ok(boxes[0].x <= 0.21 && boxes[0].x + boxes[0].w >= 0.61);
});

test("export layout: padding, frame and aspect ratios", () => {
  const auto = layoutShot(800, 450, "m", "auto", false);
  assert.equal(auto.canvasW, 800 + 56 * 2);
  assert.equal(auto.imgX, 56);
  // (a picture twice the size looks the same, only bigger)
  assert.equal(layoutShot(1600, 900, "m", "auto", false).canvasW, (800 + 56 * 2) * 2 + 2);
  const wide = layoutShot(800, 450, "m", "16:9", false);
  assert.ok(Math.abs(wide.canvasW / wide.canvasH - 16 / 9) < 0.02);
  const square = layoutShot(800, 450, "s", "1:1", true);
  assert.equal(square.canvasW, square.canvasH);
  assert.ok(square.frameH > 0);
  const none = layoutShot(640, 360, "none", "auto", false);
  assert.equal(none.canvasW, 640);
  assert.equal(none.imgX, 0);
});

test("secret detector: names with something before or after them, and the whole value", () => {
  const gone = (line: string) => findSecrets(line).reduceRight((t, h) => t.slice(0, h.start) + "#".repeat(h.end - h.start) + t.slice(h.end), line);
  for (const [line, secret] of [
    ["DB_PASSWORD=hunter2hunter2", "hunter2hunter2"], ["OPENAI_API_KEY=abcdef1234567890", "abcdef1234567890"],
    ["AWS_SECRET_ACCESS_KEY=wJalrXUtnFEMI K7MDENGbPxRfiCY", "wJalrXUtnFEMI K7MDENGbPxRfiCY"], ["GITHUB_TOKEN: 9f8e7d6c5b4a3928", "9f8e7d6c5b4a3928"],
    ["client_secret = 8f3kd93kfk29dk", "8f3kd93kfk29dk"], ['"accessToken": "abc123def",', "abc123def"], ["Password: abc12", "abc12"], ["to anna@example. com", "anna@example. com"], ["AWS SECRET ACCESS KEY=wjalrxutnfemi", "wjalrxutnfemi"], ["CLIENT SECRET VALUE: qq81hh", "qq81hh"], ["auth = { user: 'x', password: 'hunter22' }", "hunter22"], ["secret: null, token: zz91kk20", "zz91kk20"], ["password: my dog Rex", "my dog Rex"],
    ["password hunter2222", "hunter2222"], ["Authorization: Basic dXNlcjpwYXNz", "dXNlcjpwYXNz"], ["Passwort: geheim99", "geheim99"], ["Contraseña: gato123", "gato123"], ["パスワード：sakura88", "sakura88"],
    ["4111 1111 1111 1111", "4111 1111 1111 1111"], ["+91 98765 43210", "98765 43210"], ["98765 43210", "98765 43210"], ["+44 20 7946 0958", "20 7946 0958"], ["020 7946 0958", "020 7946 0958"],
    ["host 2001:db8::ff00:42:8329 up", "2001:db8::ff00:42:8329"], ["Zk3v9QpL7mXw2RtY8sBn4HcD6fGj1KaE", "Zk3v9QpL7mXw2RtY8sBn4HcD6fGj1KaE"],
  ]) {
    const left = gone(line);
    assert.ok(!left.includes(secret) && !secret.split(" ").some((w) => w.length > 3 && left.includes(w)), `${line} → ${left}`);
  }
});

test("a private key is covered from its first line to its last", () => {
  const lines = ["$ cat id_rsa", "-----BEGIN RSA PRIVATE KEY-----", "MIIEpAIBAAKCAQEA7bq5t0x9mZ1", "kq83 hhdk/22ls+aa==", "-----END RSA PRIVATE KEY-----", "$ ls"];
  assert.deepEqual(findSecretsInLines(lines).map((h) => h.length), [0, 1, 1, 1, 1, 0]);
  // cut off halfway: the text after it is itself again
  assert.deepEqual(findSecretsInLines([lines[1], lines[2], "Now you can sign in with it", "mail anna@example.com"]).map((h) => h.length), [1, 1, 0, 1]);
});

test("each box says what it covers, and a secret that can't be placed covers its line", () => {
  const w = (text: string, x: number) => ({ text, x, y: 0.1, w: 0.1, h: 0.1 });
  const line = "anna@example.com or 192.168.1.24";
  assert.deepEqual(coversForLine(line, [w("anna@example.com", 0), w("or", 0.3), w("192.168.1.24", 0.6)]).map((c) => c.label), ["anna@example.com", "192.168.1.24"]);
  const [all] = coversForLine("x", [w("a", 0), w("b", 0.5)], [{ kind: "key", text: "?", start: 90, end: 95 }]);
  assert.ok(Math.abs(all.box.w - 0.6) < 1e-9);
});

test("exports are 2x, and still fit the clipboard for a huge screen", () => {
  assert.equal(exportScale({ canvasW: 1000, canvasH: 700 }), 2);
  const k = exportScale({ canvasW: 5288, canvasH: 1600 });
  assert.ok(k < 2 && Math.round(5288 * k) <= 8192);
});

test("two readings of a picture: a secret both found is one cover, the lines around it keep their own", () => {
  const c = (label: string, x: number, y: number, w: number) => ({ label, box: { x, y, w, h: 0.04 } });
  const out = joinCovers([c("a@b.com", 0.1, 0.1, 0.3), c("a@b.con", 0.1, 0.102, 0.32), c("Hunter2", 0.1, 0.138, 0.3)]);
  assert.deepEqual(out.map((o) => o.label), ["a@b.com", "Hunter2"]);
  assert.ok(out[0].box.w >= 0.32);
});

/** w × h pixels of one colour, with rectangles of others on it */
function pixels(w: number, h: number, bg: Rgb, ...rects: [number, number, number, number, Rgb][]) {
  const px = new Uint8ClampedArray(w * h * 4);
  const fill = (x: number, y: number, rw: number, rh: number, c: Rgb) => { for (let j = y; j < y + rh; j++) for (let i = x; i < x + rw; i++) px.set([...c, 255], (j * w + i) * 4); };
  fill(0, 0, w, h, bg);
  for (const r of rects) fill(...r);
  return px;
}

test("backgrounds: colours survive the trip through OKLab", () => {
  for (const c of [[255, 255, 255], [0, 0, 0], [230, 80, 40], [20, 120, 220]] as Rgb[]) toRgb(toLab(c)).forEach((v, i) => assert.ok(Math.abs(v - c[i]) < 1.5, `${c}`));
});

test("backgrounds: the picture's own hues, and none in a grey one", () => {
  const blue = huesOf(pixels(60, 40, [250, 250, 250], [5, 5, 20, 10, [30, 90, 230]]))!;
  assert.ok(blue[0] > 240 && blue[0] < 280, `${blue}`);
  const two = huesOf(pixels(60, 40, [250, 250, 250], [0, 0, 30, 20, [30, 90, 230]], [40, 0, 12, 12, [230, 70, 40]]))!;
  assert.ok(two[1] < 60, `${two}`);
  assert.equal(huesOf(pixels(60, 40, [240, 240, 240], [5, 5, 20, 10, [30, 30, 30]])), null);
});

test("backgrounds: every one that's painted has a look; Deep is dark and Soft is light for any hue", () => {
  const image = ["blur", "color", "wallpaper", "picture", "clear"];
  for (const { id } of BACKDROPS.flatMap((g) => g.items)) assert.equal(!!fillFor(id, [40, 90]), !image.includes(id), id);
  for (let h = 0; h < 360; h += 45) {
    const mid = (id: "deep" | "soft") => { const f = fieldOf(fillFor(id, [h, h + 45])!, 9, 9), i = (4 * 9 + 4) * 4; return luma([f[i], f[i + 1], f[i + 2]]); };
    assert.ok(mid("deep") < 0.35, `deep ${h}`);
    assert.ok(mid("soft") > 0.85, `soft ${h}`);
  }
});

test("even edges: plain space is evened out, and nothing in the picture is ever cut", () => {
  const t = evenTrim(pixels(400, 300, [255, 255, 255], [20, 10, 200, 80, [0, 0, 0]]), 400, 300)!;
  assert.deepEqual([t.l, t.t, t.r, t.b], [20, 10, 180, 210]);
  const lay = layoutShot(400, 300, "none", "auto", false, t);
  assert.deepEqual([lay.cardW, lay.cardH], [200 + t.m * 2, 80 + t.m * 2]);
  // what was at 20,10 in the picture is now m from the card's corner
  assert.deepEqual([lay.imgX + t.l - lay.cardX, lay.imgY + t.t - lay.cardY], [t.m, t.m]);
  // a window or photo that reaches the edge, one that's even already, and nothing but one colour stay as they are
  assert.equal(evenTrim(pixels(400, 300, [255, 255, 255], [0, 0, 400, 30, [0, 0, 0]]), 400, 300), null);
  assert.equal(evenTrim(pixels(240, 120, [255, 255, 255], [20, 20, 200, 80, [0, 0, 0]]), 240, 120), null);
  assert.equal(evenTrim(pixels(400, 300, [255, 255, 255]), 400, 300), null);
  // the faintest grey counts as something
  assert.equal(evenTrim(pixels(400, 300, [255, 255, 255], [20, 10, 200, 80, [0, 0, 0]], [390, 200, 1, 1, [240, 240, 240]]), 400, 300)!.r, 9);
});
