// Bump the version, build a new installer and put it in <project>/releases. The running buddy
// notices it within ~2 minutes and offers an "Update" button (see src/services/update.ts).
//   npm run release            → 1.0.0 → 1.0.1
//   npm run release -- minor   → 1.0.1 → 1.1.0
//   npm run release -- 2.0.0   → exact version
//   npm run release -- test    → local test build of the next version: 1.0.7 → 1.0.8-test.1, then
//                                -test.2 … Your buddy offers it like any update, the real 1.0.8
//                                outranks every test build, and the version files are put back
//                                afterwards, so nothing needs committing.
import { copyFileSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { execSync } from "node:child_process";
import { join } from "node:path";

const conf = "src-tauri/tauri.conf.json";
const cur = JSON.parse(readFileSync(conf, "utf8")).version;
const base = cur.split(/[-+]/)[0];
const pre = cur.includes("-");
const [ma, mi, pa] = base.split(".").map(Number);
const arg = process.argv[2] ?? "patch";
const test = arg === "test";

/** "Deskbud_1.0.8-test.2_x64-setup.exe" → [1, 0, 8, 2]; a release ranks above its test builds. */
const vkey = (f) => {
  const m = f.match(/_(\d+)\.(\d+)\.(\d+)(?:-[^_]*?(\d+))?_/);
  return m ? [+m[1], +m[2], +m[3], m[4] === undefined ? Infinity : +m[4]] : [0, 0, 0, 0];
};
const cmp = (x, y) => y[0] - x[0] || y[1] - x[1] || y[2] - x[2] || (y[3] === x[3] ? 0 : y[3] > x[3] ? 1 : -1);

let next;
if (test) {
  const target = pre ? base : `${ma}.${mi}.${pa + 1}`;
  mkdirSync("releases", { recursive: true });
  const n = Math.max(0, ...readdirSync("releases")
    .map((f) => f.match(new RegExp(`^Deskbud_${target.replace(/\./g, "\\.")}-test\\.(\\d+)_x64-setup\\.exe$`)))
    .filter(Boolean).map((m) => +m[1]));
  next = `${target}-test.${n + 1}`;
} else {
  next =
    arg === "patch" ? (pre ? base : `${ma}.${mi}.${pa + 1}`) :
    arg === "minor" ? `${ma}.${mi + 1}.0` :
    arg === "major" ? `${ma + 1}.0.0` :
    /^\d+\.\d+\.\d+$/.test(arg) ? arg : null;
}
if (!next) { console.error("usage: npm run release [-- patch|minor|major|x.y.z|test]"); process.exit(1); }

const VERSION_FILES = ["package.json", conf, "src-tauri/Cargo.toml", "src-tauri/Cargo.lock"];
const saved = Object.fromEntries(VERSION_FILES.map((f) => [f, readFileSync(f, "utf8")]));
const edit = (file, re) => {
  const s = readFileSync(file, "utf8");
  if (!re.test(s)) throw new Error(`version not found in ${file}`);
  writeFileSync(file, s.replace(re, `$1${next}"`));
};
edit("package.json", /("version":\s*")[^"]+"/);
edit(conf, /("version":\s*")[^"]+"/);
edit("src-tauri/Cargo.toml", /^(version\s*=\s*")[^"]+"/m);
console.log(`\nDeskbud ${cur} → ${next}${test ? " (local test build)" : ""}, building installer…\n`);

try {
  execSync("npx tauri build --bundles nsis", { stdio: "inherit" });

  // Cargo may keep its build cache anywhere (see src-tauri/.cargo/config.toml); ask it where.
  const targetDir = JSON.parse(execSync("cargo metadata --format-version 1 --no-deps", { cwd: "src-tauri", encoding: "utf8" })).target_directory;
  const name = `Deskbud_${next}_x64-setup.exe`;
  const built = join(targetDir, "release", "bundle", "nsis", name);

  const put = (dir) => { mkdirSync(dir, { recursive: true }); copyFileSync(built, join(dir, name)); };
  put("releases");
  // Transition: builds up to v1.0.2 look in the old in-project bundle folder. Harmless to keep.
  put("src-tauri/target/release/bundle/nsis");

  // Keep the 5 newest installers (test builds included).
  const olds = readdirSync("releases").filter((f) => f.endsWith("-setup.exe")).sort((a, b) => cmp(vkey(a), vkey(b))).slice(5);
  for (const f of olds) rmSync(join("releases", f));

  console.log(`\n✓ Built v${next} → releases\\${name}\n  Your buddy will offer the update within ~2 minutes (or tray → Check for updates).\n`);
} finally {
  // A test build leaves the repo's version untouched (so it never needs committing).
  if (test) for (const [f, s] of Object.entries(saved)) writeFileSync(f, s);
}
