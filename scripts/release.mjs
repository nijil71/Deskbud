// Bump the version, build a new installer and put it in <project>/releases. The running buddy
// notices it within ~2 minutes and offers an "Update" button (see src/services/update.ts).
//   npm run release            → 1.0.0 → 1.0.1
//   npm run release -- minor   → 1.0.1 → 1.1.0
//   npm run release -- 2.0.0   → exact version
//   npm run release -- test    → local test build of the next version: 1.0.7 → 1.0.8-test.1, then
//                                -test.2 … (or on from the newest test build in releases/, if
//                                that's higher). Your buddy offers it like any update, the real 1.0.8
//                                outranks every test build. The version files aren't touched, so
//                                nothing needs committing. Built with the quick "local" profile
//                                (src-tauri/Cargo.toml).
//   npm run release -- test full → the same, built exactly like a public release (slow). Do this
//                                before publishing, and to judge size, memory or speed.
import { copyFileSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { execFileSync, execSync } from "node:child_process";
import { join } from "node:path";

const conf = "src-tauri/tauri.conf.json";
const cur = JSON.parse(readFileSync(conf, "utf8")).version;
const base = cur.split(/[-+]/)[0];
const pre = cur.includes("-");
const [ma, mi, pa] = base.split(".").map(Number);
const arg = process.argv[2] ?? "patch";
const test = arg === "test";
const quick = test && process.argv[3] !== "full";
if (test && process.argv[3] && quick) { console.error("usage: npm run release [-- patch|minor|major|x.y.z|test|test full]"); process.exit(1); }

/** "Deskbud_1.0.8-test.2_x64-setup.exe" → [1, 0, 8, 2]; a release ranks above its test builds. */
const vkey = (f) => {
  const m = f.match(/_(\d+)\.(\d+)\.(\d+)(?:-[^_]*?(\d+))?_/);
  return m ? [+m[1], +m[2], +m[3], m[4] === undefined ? Infinity : +m[4]] : [0, 0, 0, 0];
};
const cmp = (x, y) => y[0] - x[0] || y[1] - x[1] || y[2] - x[2] || (y[3] === x[3] ? 0 : y[3] > x[3] ? 1 : -1);

let next;
if (test) {
  mkdirSync("releases", { recursive: true });
  // Count on from the newest test build, even when it's further ahead (2.0.0-test.9 while the repo
  // says 1.0.19): a lower one would never be offered to a buddy that runs it.
  const first = [...(pre ? [ma, mi, pa] : [ma, mi, pa + 1]), 0];
  const tests = readdirSync("releases").filter((f) => /^Deskbud_\d+\.\d+\.\d+-test\.\d+_x64-setup\.exe$/.test(f)).map(vkey);
  const [a, b, c, n] = [first, ...tests].sort(cmp)[0];
  next = `${a}.${b}.${c}-test.${n + 1}`;
} else {
  next =
    arg === "patch" ? (pre ? base : `${ma}.${mi}.${pa + 1}`) :
    arg === "minor" ? `${ma}.${mi + 1}.0` :
    arg === "major" ? `${ma + 1}.0.0` :
    /^\d+\.\d+\.\d+$/.test(arg) ? arg : null;
}
if (!next) { console.error("usage: npm run release [-- patch|minor|major|x.y.z|test|test full]"); process.exit(1); }

const edit = (file, re) => {
  const s = readFileSync(file, "utf8");
  if (!re.test(s)) throw new Error(`version not found in ${file}`);
  writeFileSync(file, s.replace(re, `$1${next}"`));
};
if (!test) {
  edit("package.json", /("version":\s*")[^"]+"/);
  edit(conf, /("version":\s*")[^"]+"/);
  edit("src-tauri/Cargo.toml", /^(version\s*=\s*")[^"]+"/m);
}
console.log(`\nDeskbud ${cur} → ${next}${test ? ` (local test build, ${quick ? "quick" : "full release"} settings)` : ""}, building installer…\n`);

if (test) {
  // The version goes in from outside: editing the files would make Cargo start over each time, and a
  // build stopped halfway would leave the test version in them. (Node runs the CLI itself: no shell,
  // so the JSON needs no quoting.)
  const args = ["build", "--bundles", "nsis", "--config", JSON.stringify({ version: next }), ...(quick ? ["--", "--profile", "local"] : [])];
  execFileSync(process.execPath, ["node_modules/@tauri-apps/cli/tauri.js", ...args], { stdio: "inherit", env: { ...process.env, DESKBUD_TEST_VERSION: next } });
} else {
  execSync("npx tauri build --bundles nsis", { stdio: "inherit" });
}

// Cargo may keep its build cache anywhere (see src-tauri/.cargo/config.toml); ask it where.
const targetDir = JSON.parse(execSync("cargo metadata --format-version 1 --no-deps", { cwd: "src-tauri", encoding: "utf8" })).target_directory;
const name = `Deskbud_${next}_x64-setup.exe`;
const built = join(targetDir, quick ? "local" : "release", "bundle", "nsis", name);

const put = (dir) => { mkdirSync(dir, { recursive: true }); copyFileSync(built, join(dir, name)); };
put("releases");
// Transition: builds up to v1.0.2 look in the old in-project bundle folder. Harmless to keep.
put("src-tauri/target/release/bundle/nsis");

// Keep the 5 newest installers (test builds included).
const olds = readdirSync("releases").filter((f) => f.endsWith("-setup.exe")).sort((a, b) => cmp(vkey(a), vkey(b))).slice(5);
for (const f of olds) rmSync(join("releases", f));

console.log(`\n✓ Built v${next} → releases\\${name}\n  Your buddy will offer the update within ~2 minutes (or tray → Check for updates).\n`);
