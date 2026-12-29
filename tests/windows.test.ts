// The small windows may only call the commands listed for them in src-tauri/src/lib.rs
// (WINDOW_COMMANDS). A call that's missing there fails only in the real app, so it's checked here:
// every command named in a page's code, and in everything that code imports, has to be in its list.
import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { dirname, resolve } from "node:path";

const root = resolve(import.meta.dirname, "..");
const lib = readFileSync(resolve(root, "src-tauri/src/lib.rs"), "utf8").replace(/\r\n/g, "\n");
const handler = lib.slice(lib.indexOf("generate_handler!["));
const commands = new Set([...handler.slice(0, handler.indexOf("])")).matchAll(/(\w+),/g)].map((m) => m[1]));

const table = lib.slice(lib.indexOf("const WINDOW_COMMANDS"));
const lists = new Map([...table.slice(0, table.indexOf("\n];")).matchAll(/\("([a-z-]+)", &\[([^\]]*)\]\)/g)]
  .map((m) => [m[1], [...m[2].matchAll(/"(\w+)"/g)].map((x) => x[1]).sort()]));

const file = (p: string) => [p, `${p}.ts`, `${p}/index.ts`].find((f) => existsSync(f) && statSync(f).isFile());

/** Every command named in `page` or in what it imports (type-only imports leave nothing behind). */
export function calls(page: string): string[] {
  const seen = new Set<string>(), todo = [resolve(root, page)], out = new Set<string>();
  while (todo.length) {
    const f = todo.pop()!;
    if (seen.has(f)) continue;
    seen.add(f);
    const src = readFileSync(f, "utf8").replace(/import\s+type\s[^;]+;/g, "");
    for (const m of src.matchAll(/(?:from|import)\s*\(?\s*["'](\.[^"']+)["']/g)) {
      const to = file(resolve(dirname(f), m[1]));
      if (to?.endsWith(".ts")) todo.push(to);
    }
    for (const m of src.matchAll(/import\.meta\.glob[^(]*\(\s*["']([^"']+)\/\*([^"']+)["']/g)) {
      const dir = resolve(dirname(f), m[1]);
      for (const n of readdirSync(dir)) if (n.endsWith(m[2])) todo.push(resolve(dir, n));
    }
    for (const m of src.matchAll(/["'`](\w+)["'`]/g)) if (commands.has(m[1])) out.add(m[1]);
  }
  return [...out].sort();
}

const PAGES: [string, string][] = [
  ["studio", "src/studio/studio.ts"], ["welcome", "src/welcome/welcome.ts"], ["pin-", "src/pin/pin.ts"],
  ["ai-fx", "src/ai/fx.ts"], ["ai-organize", "src/ai/organize.ts"],
];

test("each small window may call exactly what its page uses", () => {
  assert.ok(commands.size > 150, `read the handler list: ${commands.size}`);
  for (const [win, page] of PAGES) assert.deepEqual(lists.get(win) ?? [], calls(page), win);
  assert.equal(lists.size, PAGES.length);
});

test("what matters most stays out of the small windows", () => {
  for (const [win, l] of lists) for (const c of ["shell_open", "file_do", "recycle_files", "tg_send_files", "my_details", "update_install", "inbox_answer", "plugs_add"]) {
    assert.ok(!l.includes(c), `${win}: ${c}`);
  }
});

test("every address a page fetches is allowed by the content security policy", () => {
  const conf = JSON.parse(readFileSync(resolve(root, "src-tauri/tauri.conf.json"), "utf8"));
  const csp = conf.app.security.csp as Record<string, string>;
  assert.equal(csp["script-src"], "'self'", "no inline or made-up code");
  const allowed = csp["connect-src"].split(" ").map((a) => a.replace(":*", ""));
  const files = readdirSync(resolve(root, "src"), { recursive: true }).map(String).filter((f) => f.endsWith(".ts") && !/^(dev|site)[\\/]/.test(f));
  let found = 0;
  for (const f of files) {
    const src = readFileSync(resolve(root, "src", f), "utf8");
    if (!/\bfetch\(/.test(src)) continue;
    // straight in the call, or kept in a name that's used in one
    const urls = [...src.matchAll(/fetch\(\s*[`"'](https?:\/\/[^/`"'$:]+)/g)].map((m) => m[1]);
    for (const m of src.matchAll(/(?:const|let)\s+(\w+)\s*=\s*[`"'](https?:\/\/[^/`"'$:]+)/g)) {
      if (new RegExp(`fetch\\((?:\\s*${m[1]}\\b|\`\\$\\{${m[1]}\\})`).test(src)) urls.push(m[2]);
    }
    for (const u of urls) { found++; assert.ok(allowed.includes(u), `${f}: ${u}`); }
  }
  assert.ok(found >= 5, `found ${found}`);
});
