// Settings → AI (loaded by panel.ts through its extra-groups hook, from src/ai/*.panel.ts).
//  • one switch for all of it, then one per helper, each showing what it downloads
//  • which model each kind of work runs on: Deskbud's, a .gguf file, a model server on this PC, or
//    a cloud API with your key (with a Test button, and a plain warning about what leaves the PC)
//  • the downloads: progress, Cancel, Retry, Remove
// The settings live in ai.json (aicfg.rs); downloads in models.rs.
import { withKeys } from "../shared/hotkeys";
import { invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import { onAiCfg, setAi, type AiCfg, type Choice, type Role } from "./aicfg";
import { askTwice } from "../shared/sure";
import { FEATURES, downloadFor, size, type DlState, type FeatureId } from "./aiplan";

export interface Helpers {
  row: (label: string, h: string, control: string, cls?: string, id?: string) => string;
  hint: (short: string, more?: string) => string;
  sw: (id: string, on: boolean, extra?: string) => string;
  subs: (id: string, on: boolean, html: string) => string;
  fold: (id: string, title: string, note: string, body: string, found?: boolean, cls?: string) => string;
  esc: (s: string) => string;
  icon: (name: string) => string;
  toast: (msg: string) => void;
}

const ROLES: { id: Role; title: string; text: string }[] = [
  { id: "writing", title: "Writing", text: "Text actions and fixes" },
  { id: "brain", title: "Files and phone", text: "Tidy, Find anything (reading files and pictures) and the phone assistant" },
  { id: "embed", title: "Search", text: "Find anything's search" },
];

const DEFAULT_MODEL: Record<Role, string> = {
  writing: "Deskbud Mind",
  brain: "Deskbud Mind, with its picture reader",
  embed: "Qwen3 Embedding 0.6B",
};

const PRESETS = [
  { label: "Ollama", url: "http://localhost:11434/v1" },
  { label: "LM Studio", url: "http://localhost:1234/v1" },
  { label: "llama.cpp", url: "http://localhost:8080/v1" },
];

const CSS = `
.ai-st { flex: none; font-size: var(--fs-1); color: var(--muted); white-space: nowrap; }
.ai-st.err { color: #b45309; }
.ai-tag { font-size: var(--fs-1); font-weight: 700; padding: 0 5px; margin-left: 5px; border-radius: 5px; border: 1px solid var(--hair); color: var(--muted); vertical-align: 1px; }
.ai-ram { opacity: .55; }
.ai-role { padding: 8px 0; border-top: 1px solid var(--hair); }
.ai-role:first-of-type { border-top: 0; }
.ai-role .setting { border-top: 0; padding: 4px 0; }
.ai-f { display: grid; gap: 6px; margin: 4px 0 6px; }
.ai-f label { display: grid; gap: 2px; font-size: var(--fs-2); color: var(--muted); }
.ai-f input[type=text], .ai-f input[type=password], .ai-f input:not([type]), .ai-f select { width: 100%; box-sizing: border-box; }
.ai-f .ck { display: flex; gap: 6px; align-items: center; color: inherit; }
.ai-f .chip { max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.ai-f, .ai-f .row { min-width: 0; max-width: 100%; }
.ai-f .row { display: flex; gap: 6px; flex-wrap: wrap; align-items: center; }
.ai-out { font-size: var(--fs-2); color: var(--muted); }
.ai-out.ok { color: var(--green, #2da44e); } .ai-out.bad { color: #b45309; }
.ai-dl { display: grid; grid-template-columns: minmax(0, 1fr) auto; overflow-wrap: anywhere; gap: 2px 10px; align-items: center; padding: 7px 0; border-top: 1px solid var(--hair); }
.ai-dl:first-child { border-top: 0; }
.ai-dl small { grid-column: 1; color: var(--muted); font-size: var(--fs-1); }
.ai-dl .act { grid-row: 1 / span 2; grid-column: 2; display: flex; gap: 6px; align-items: center; }
.ai-t { padding: 8px 0; border-top: 1px solid var(--hair); }
.ai-t summary { cursor: pointer; color: var(--muted); font-size: var(--fs-1); }
.ai-t ul { margin: 6px 0 0; padding-left: 18px; font-size: var(--fs-2); color: var(--muted); }
.ai-t .setting { border-top: 0; padding: 0 0 2px; }
.ai-new { padding: 10px; margin: 8px 0; border: 1px solid var(--hair); border-radius: 10px; }
.ai-new code { display: block; margin: 6px 0; font-size: var(--fs-1); overflow-wrap: anywhere; user-select: text; }
.ai-bar { grid-column: 1; height: 6px; border-radius: 4px; background: var(--soft); overflow: hidden; }
.ai-bar i { display: block; height: 100%; width: 0; background: var(--ink); transition: width .4s; }
`;

export const group = {
  id: "ai",
  label: "AI",
  icon: "pencil",
  about: "Optional helpers, on this PC. Off until you switch them on.",
  html: (H: Helpers) => `
    <section class="card">
      ${H.row("Use AI helpers", H.hint("Off: no model runs, no hotkeys are taken and nothing downloads.", "Everything runs on this PC on Deskbud's own models, downloaded when you switch a helper on, unless you pick a model of your own below. Each helper is its own switch."), H.sw("aion", false))}
      ${H.subs("aisubs", false, FEATURES.map((f) => H.row(
        `${f.title}${f.experimental ? `<span class="ai-tag">Experimental</span>` : ""}`,
        H.hint(withKeys(f.text), withKeys(f.more)),
        `<span class="ai-st" data-st="${f.id}"></span>${H.sw(`aif-${f.id}`, false, `data-f="${f.id}"`)}`,
        "", `aiw-${f.id}`)).join(""))}
    </section>
    <section class="card folds">
      ${H.fold("aiModels", "Models", "His own, or one of yours", `
      <p class="muted">Deskbud's own models run on this PC. You can use your own instead: a .gguf file, a model server such as Ollama or LM Studio, or a cloud API with your key.</p>
      <div id="aiRoles"></div>`, false, "when-on off")}
      ${H.fold("aiToolCard", "Tools", "GitHub, Notion, a database and more", `
      <p class="muted">Give him tools for other apps: GitHub, Notion, a calendar, a database. Anything with an MCP server works. Then ask in your own words, by typing, by voice or from your phone. He shows you what he's about to send before a tool changes anything.</p>
      <div id="aiTools"></div>
      <div id="aiFound"></div>
      <div class="ai-f"><label>Add a tool<textarea id="aiPaste" rows="2" spellcheck="false" placeholder="npx -y some-mcp-server, a web address, or the JSON from its page"></textarea></label>
        <div class="row"><button class="btn" id="aiRead">Add…</button><span class="ai-out" id="aiToolOut"></span></div></div>
      <div id="aiNew"></div>`, false, "when-on off")}
      ${H.fold("aiDownloads", "Downloads", "", `
      <p class="muted" id="aiDlSum"></p>
      <div id="aiDl"></div>`, false, "when-on off")}
    </section>`,

  bind: (view: HTMLElement, H: Helpers) => {
    if (!document.getElementById("ai-css")) document.head.insertAdjacentHTML("beforeend", `<style id="ai-css">${CSS}</style>`);
    const q = <T extends HTMLElement = HTMLElement>(s: string) => view.querySelector<T>(s);
    const offs: (() => void)[] = [];
    let cfg: AiCfg | null = null;
    let dl: DlState | null = null;

    // ---- the switches
    const master = q<HTMLInputElement>("#aion")!;
    master.onchange = () => setAi({ on: master.checked });
    view.querySelectorAll<HTMLInputElement>("input[data-f]").forEach((i) => (i.onchange = () => {
      const f = i.dataset.f as FeatureId;
      const n = dl?.needs[f];
      if (i.checked && n?.too_small && !ownModel(f)) {
        i.checked = false;
        H.toast(f === "talk" ? "That needs 6 GB of RAM" : "That needs 6 GB of RAM, or a model of your own (below)");
        return;
      }
      setAi({ [f]: i.checked, ...(i.checked ? { on: true } : {}) });
    }));

    /** this helper runs on a model of yours, so this PC's RAM doesn't matter */
    const ownModel = (f: FeatureId) => {
      if (!cfg || f === "talk") return false; // (his ears are always his own)
      const r: Role = f === "writing" || f === "fix_in_place" || f === "prewarm" ? "writing" : "brain";
      return cfg.models[r].kind === "local" || cfg.models[r].kind === "cloud";
    };

    /** models and downloads only matter once the helpers are on (or while something's still on the disk to remove) */
    const drawCards = () => {
      document.getElementById("aiModels")?.classList.toggle("off", !cfg?.on);
      document.getElementById("aiToolCard")?.classList.toggle("off", !cfg?.on);
      document.getElementById("aiDownloads")?.classList.toggle("off", !cfg?.on && !dl?.packs.some((p) => p.done > 0 || p.state === "ready"));
    };

    const drawSwitches = () => {
      if (!cfg) return;
      master.checked = cfg.on;
      document.getElementById("aisubs")?.classList.toggle("off", !cfg.on);
      for (const f of FEATURES) {
        const i = q<HTMLInputElement>(`#aif-${f.id}`);
        if (i) i.checked = !!cfg[f.id];
        // Better writing and pre-warm only mean something with writing help on
        q(`#aiw-${f.id}`)?.classList.toggle("dim", !!f.needs && !f.needs.some((n) => cfg![n]));
      }
      drawStatus();
      drawCards();
    };

    /** each switch's note: its download before it's on, and how that's going after. Nothing once it works. */
    const drawStatus = () => {
      if (!cfg || !dl) return;
      for (const f of FEATURES) {
        const el = q(`[data-st="${f.id}"]`);
        if (!el) continue;
        const n = dl.needs[f.id];
        const on = cfg.on && !!cfg[f.id];
        let text = "", cls = "";
        if (n?.too_small && !ownModel(f.id)) { text = "Needs 6 GB of RAM"; cls = "err"; }
        else if (n && n.packs.length) {
          const ps = dl.packs.filter((p) => n.packs.includes(p.id));
          const left = ps.filter((p) => p.state !== "ready");
          const err = left.find((p) => p.state === "error");
          if (!left.length) text = "";
          else if (err) { text = "Download failed"; cls = "err"; }
          else if (on) {
            const total = ps.reduce((a, p) => a + p.size, 0), done = ps.reduce((a, p) => a + Math.min(p.done, p.size), 0);
            text = left.some((p) => p.state === "downloading") ? `Downloading ${Math.floor((done / total) * 100)}%` : dl.paused ? "Paused" : "Waiting to download";
          } else text = `${size(downloadFor([f.id], dl).bytes)} download`;
        } else if (f.id === "autofix") text = on ? "" : "No download";
        el.textContent = text;
        el.className = `ai-st ${cls}`;
      }
    };

    // ---- the models, one kind of work at a time
    const roles = q("#aiRoles")!;
    /** what's being typed for each role, kept until Save */
    const draft: Partial<Record<Role, Choice & { key?: string }>> = {};
    const choiceOf = (r: Role): Choice & { key?: string } => draft[r] ?? (cfg?.models[r] ?? { kind: "default" });

    const roleHtml = (r: (typeof ROLES)[number]) => {
      const c = choiceOf(r.id);
      const kinds: [Choice["kind"], string][] = [["default", "Deskbud's model"], ["file", "A .gguf file"], ["local", "A model server on this PC"], ["cloud", "A cloud API"]];
      let f = "";
      if (c.kind === "default") f = `<p class="muted">${DEFAULT_MODEL[r.id]}, on this PC.</p>`;
      else if (c.kind === "file") f = `<label>The model file (.gguf)<input data-k="path" placeholder="C:\\models\\my-model.gguf" value="${H.esc(c.path ?? "")}"></label>
        <p class="muted">Run by Deskbud's engine on this PC${r.id === "brain" ? "; a picture reader (mmproj) next to it is used if its name matches" : ""}.</p>`;
      else if (c.kind === "local") f = `<div class="row">${PRESETS.map((p) => `<button class="chip" data-url="${p.url}">${p.label}</button>`).join("")}</div>
        <label>Address (ends in /v1)<input data-k="url" placeholder="http://localhost:11434/v1" value="${H.esc(c.url ?? "")}"></label>
        <label>Model name<input data-k="model" placeholder="e.g. qwen3:4b" value="${H.esc(c.model ?? "")}"></label>
        ${r.id === "embed" ? "" : `<label class="ck"><input type="checkbox" data-k="vision" ${c.vision ? "checked" : ""}> It can look at pictures</label>`}`;
      else {
        const anth = c.provider === "anthropic";
        const host = (() => { try { return anth ? "Anthropic" : new URL(c.url || "https://api.openai.com/v1").host; } catch { return "that service"; } })();
        f = `<label>Service<select data-k="provider"><option value="openai" ${anth ? "" : "selected"}>OpenAI, or any OpenAI-compatible API</option>${r.id === "embed" ? "" : `<option value="anthropic" ${anth ? "selected" : ""}>Anthropic (Claude)</option>`}</select></label>
          ${anth ? "" : `<label>Address (ends in /v1)<input data-k="url" placeholder="https://api.openai.com/v1" value="${H.esc(c.url ?? "")}"></label>`}
          <label>Model name<input data-k="model" placeholder="${anth ? "claude-opus-5-5" : r.id === "embed" ? "text-embedding-3-small" : "e.g. gpt-5-mini"}" value="${H.esc(c.model ?? "")}"></label>
          <label>Your API key<input type="password" data-k="key" autocomplete="off" placeholder="${cfg?.keys[r.id] ? "Saved (type a new one to change it)" : "Paste your key"}" value="${H.esc(c.key ?? "")}"></label>
          ${r.id === "embed" ? "" : `<label class="ck"><input type="checkbox" data-k="vision" ${c.vision ? "checked" : ""}> It can look at pictures</label>`}
          <p class="muted warn">What this work reads goes to ${H.esc(host)}: ${r.id === "writing" ? "the text you select or fix" : r.id === "brain" ? "the contents of files it sorts or reads, pictures, and your phone messages" : "pieces of your files' text, to search them"}. The key is kept encrypted on this PC.</p>`;
      }
      return `<div class="ai-role" data-role="${r.id}">
        ${H.row(`<b>${r.title}</b>`, `<small>${r.text}</small>`, `<select data-k="kind" aria-label="${r.title}: model">${kinds.map(([k, l]) => `<option value="${k}" ${c.kind === k ? "selected" : ""}>${l}</option>`).join("")}</select>`)}
        <div class="ai-f">${f}
          <div class="row"><button class="btn primary" data-act="save" hidden>Save</button><button class="btn" data-act="test">Test</button><span class="ai-out" data-out></span></div>
        </div>
      </div>`;
    };

    const drawRole = (r: (typeof ROLES)[number]) => {
      const old = roles.querySelector(`[data-role="${r.id}"]`);
      const html = roleHtml(r);
      if (old) old.outerHTML = html; else roles.insertAdjacentHTML("beforeend", html);
      wireRole(r);
    };

    const wireRole = (r: (typeof ROLES)[number]) => {
      const el = roles.querySelector<HTMLElement>(`[data-role="${r.id}"]`)!;
      const saveBtn = el.querySelector<HTMLButtonElement>('[data-act="save"]')!;
      const dirty = () => { saveBtn.hidden = false; };
      const read = (): Choice & { key?: string } => {
        const v = (k: string) => el.querySelector<HTMLInputElement>(`[data-k="${k}"]`);
        const kind = (v("kind") as unknown as HTMLSelectElement).value as Choice["kind"];
        const vision = !!v("vision")?.checked;
        if (kind === "file") return { kind, path: v("path")?.value.trim() ?? "" };
        if (kind === "local") return { kind, url: v("url")?.value.trim() ?? "", model: v("model")?.value.trim() ?? "", vision };
        if (kind === "cloud") {
          const provider = ((v("provider") as unknown as HTMLSelectElement | null)?.value ?? "openai") as "openai" | "anthropic";
          return { kind, provider, url: provider === "anthropic" ? "https://api.anthropic.com/v1" : v("url")?.value.trim() || "https://api.openai.com/v1", model: v("model")?.value.trim() ?? "", vision, key: v("key")?.value.trim() || undefined };
        }
        return { kind: "default" };
      };
      // the kind or service changes the fields: draw again, keeping what's typed
      el.querySelectorAll<HTMLSelectElement>('select[data-k="kind"], select[data-k="provider"]').forEach((s) => (s.onchange = () => {
        const c = read();
        draft[r.id] = c;
        drawRole(r);
        // Deskbud's model needs nothing typed: it's saved at once
        if (c.kind === "default") void save(r, c);
        else roles.querySelector<HTMLButtonElement>(`[data-role="${r.id}"] [data-act="save"]`)!.hidden = false;
      }));
      el.querySelectorAll<HTMLInputElement>("input").forEach((i) => (i.oninput = () => { draft[r.id] = read(); dirty(); }));
      el.querySelectorAll<HTMLButtonElement>("[data-url]").forEach((b) => (b.onclick = () => {
        const u = el.querySelector<HTMLInputElement>('[data-k="url"]');
        if (u) u.value = b.dataset.url!;
        draft[r.id] = read(); dirty();
      }));
      saveBtn.onclick = () => void save(r, read());
      el.querySelector<HTMLButtonElement>('[data-act="test"]')!.onclick = async () => {
        if (!saveBtn.hidden) await save(r, read());
        out(r.id, "Testing…", "");
        void emit("ai:test", { role: r.id });
      };
    };

    const out = (role: Role, text: string, cls: "" | "ok" | "bad") => {
      const o = roles.querySelector(`[data-role="${role}"] [data-out]`);
      if (o) { o.textContent = text; o.className = `ai-out ${cls}`; }
    };

    const save = async (r: (typeof ROLES)[number], c: Choice & { key?: string }) => {
      const { key, ...choice } = c;
      if (choice.kind === "file" && !choice.path.toLowerCase().endsWith(".gguf")) return out(r.id, "Pick a .gguf file", "bad");
      if ((choice.kind === "local" || choice.kind === "cloud") && !/^https?:\/\//.test(choice.url)) return out(r.id, "The address starts with http:// or https://", "bad");
      if ((choice.kind === "local" || choice.kind === "cloud") && !choice.model) return out(r.id, "Type the model's name", "bad");
      if (choice.kind === "cloud" && !key && !cfg?.keys[r.id]) return out(r.id, "Paste your API key", "bad");
      if (key) await emit("ai:key", { role: r.id, key });
      delete draft[r.id];
      setAi({ models: { [r.id]: choice } });
      H.toast("Saved");
    };

    // ---- downloads
    const dlList = q("#aiDl")!;
    let shape = "";
    const drawDownloads = () => {
      if (!dl) return;
      const sum = q("#aiDlSum")!;
      const here = dl.packs.filter((p) => p.state === "ready").reduce((a, p) => a + p.size, 0);
      sum.textContent = dl.busy ? `Downloading: ${size(dl.done)} of ${size(dl.total)}. You can keep working; it carries on after a restart.`
        : here ? `${size(here)} on this PC, in %LOCALAPPDATA%\\Deskbud. Turning a helper off keeps its files; Remove frees the space.`
        : "Nothing downloaded yet. Switching a helper on downloads what it needs.";
      // (folded, it still says what's going on)
      q("#aiDownloads > summary small")!.textContent = dl.packs.some((p) => p.state === "error") ? "Something didn't download" : dl.busy ? `${size(dl.done)} of ${size(dl.total)}` : here ? `${size(here)} on this PC` : "Nothing yet";
      // draw again only when something other than the numbers changed (so buttons stay put)
      const s = dl.packs.map((p) => `${p.id}:${p.state}:${p.needed}:${p.error}`).join("|") + dl.busy;
      if (s !== shape) {
        shape = s;
        dlList.innerHTML = dl.packs.filter((p) => p.state !== "missing" || p.done > 0 || p.needed).map((p) => {
          const act = p.state === "downloading" ? `<button class="btn" data-dl="cancel">Pause</button>`
            : p.state === "error" || p.state === "paused" ? `<button class="btn" data-dl="retry">${p.state === "paused" ? "Resume" : "Retry"}</button>`
            : (p.state === "ready" || p.done > 0) && !p.needed ? `<button class="btn" data-dl="remove" data-id="${p.id}">Remove</button>` : "";
          return `<div class="ai-dl" data-p="${p.id}"><span><b>${H.esc(p.title[0].toUpperCase() + p.title.slice(1))}</b> <span class="ai-ram" data-sz>${size(p.size)}</span></span>
            <div class="act"><span class="ai-st" data-pst></span>${act}</div>
            ${p.state === "downloading" || p.state === "waiting" || p.state === "paused" ? `<span class="ai-bar"><i data-bar></i></span>` : ""}
            <small>${H.esc(p.source)} · ${H.esc(p.license)}${p.error ? ` · <span class="muted warn">${H.esc(p.error)}</span>` : ""}</small></div>`;
        }).join("") || `<p class="muted">—</p>`;
        dlList.querySelectorAll<HTMLButtonElement>("[data-dl]").forEach((b) => (b.onclick = () => {
          const a = b.dataset.dl!;
          if (a === "remove") void emit("ai:dl-remove", { id: b.dataset.id });
          else void emit(a === "cancel" ? "ai:dl-cancel" : "ai:dl-retry");
        }));
      }
      for (const p of dl.packs) {
        const row = dlList.querySelector(`[data-p="${p.id}"]`);
        if (!row) continue;
        const pct = Math.floor((Math.min(p.done, p.size) / p.size) * 100);
        const st = row.querySelector<HTMLElement>("[data-pst]")!;
        st.textContent = p.state === "ready" ? (p.needed ? "In use" : "Downloaded") : p.state === "downloading" ? `${pct}%` : p.state === "waiting" ? "Waiting" : p.state === "paused" ? `Paused at ${pct}%` : p.state === "error" ? "Failed" : p.done ? `${pct}% downloaded` : "";
        st.className = `ai-st ${p.state === "error" ? "err" : ""}`;
        const bar = row.querySelector<HTMLElement>("[data-bar]");
        if (bar) bar.style.width = `${pct}%`;
      }
    };

    // ---- tools of other makers (src-tauri/src/ai/plugs.rs)
    type Server = { name: string; command: string; args: string[]; env: Record<string, string> };
    type Plug = { id: number; name: string; command: string; args: string[]; on: boolean; tools: { name: string; about: string; looks: boolean }[] };
    const tOut = (t: string, cls: "" | "ok" | "bad" = "") => { const o = q("#aiToolOut")!; o.textContent = t; o.className = `ai-out ${cls}`; };
    const line = (s: { command: string; args: string[] }) => [s.command, ...s.args].map((a) => (/\s/.test(a) ? `"${a}"` : a)).join(" ");
    const drawTools = async () => {
      const [list, found] = await Promise.all([invoke<Plug[]>("plugs_list").catch(() => [] as Plug[]), invoke<Server[]>("plugs_found").catch(() => [] as Server[])]);
      const el = q("#aiTools");
      if (!el) return;
      el.innerHTML = list.map((p) => `<div class="ai-t" data-id="${p.id}">
        ${H.row(`<b>${H.esc(p.name)}</b>`, "", `<button class="btn" data-rm>Remove</button>${H.sw(`plug-${p.id}`, p.on)}`)}
        <details><summary>${p.tools.length} tool${p.tools.length === 1 ? "" : "s"}</summary><ul>${p.tools.map((t) => `<li>${H.esc(t.name.replace(/[_-]/g, " "))}${t.looks ? "" : " · asks first"}</li>`).join("")}</ul></details></div>`).join("");
      el.querySelectorAll<HTMLElement>("[data-id]").forEach((r) => {
        const id = Number(r.dataset.id);
        r.querySelector<HTMLInputElement>("input")!.onchange = (e) => void invoke("plugs_switch", { id, on: (e.target as HTMLInputElement).checked }).catch((x) => { H.toast(String(x)); void drawTools(); });
        askTwice(r.querySelector<HTMLButtonElement>("[data-rm]")!, "Remove it?", () => void invoke("plugs_remove", { id }).then(() => H.toast("Removed"), (x) => H.toast(String(x))).then(drawTools));
      });
      const f = q("#aiFound")!;
      f.innerHTML = found.length ? `<p class="muted">Already in your other AI apps:</p><div class="row ai-f"><div class="row">${found.map((s, i) => `<button class="chip" data-f="${i}">+ ${H.esc(s.name)}</button>`).join("")}</div></div>` : "";
      f.querySelectorAll<HTMLButtonElement>("[data-f]").forEach((x) => (x.onclick = () => offer([found[Number(x.dataset.f)]])));
    };
    /** Exactly what will run, before it runs: a tool server is a program on your PC. */
    const offer = (l: Server[]) => {
      const n = q("#aiNew")!;
      tOut("");
      n.innerHTML = l.map((s, i) => `<div class="ai-new" data-n="${i}"><b>${H.esc(s.name)}</b><code>${H.esc(line(s))}</code>
        <p class="muted">This runs a program on your PC, with your rights. Add it only if you trust who made it.${Object.keys(s.env).length ? ` Its keys (${H.esc(Object.keys(s.env).join(", "))}) are kept encrypted on this PC.` : ""}</p>
        <div class="ai-f"><div class="row"><button class="btn primary" data-yes>Add it</button><button class="btn" data-no>Cancel</button><span class="ai-out" data-o></span></div></div></div>`).join("");
      n.querySelectorAll<HTMLElement>("[data-n]").forEach((d) => {
        const s = l[Number(d.dataset.n)], yes = d.querySelector<HTMLButtonElement>("[data-yes]")!, o = d.querySelector<HTMLElement>("[data-o]")!;
        d.querySelector<HTMLButtonElement>("[data-no]")!.onclick = () => d.remove();
        yes.onclick = async () => {
          yes.disabled = true;
          o.className = "ai-out"; o.textContent = "Starting it… the first time can take a minute";
          try {
            const p = await invoke<Plug>("plugs_add", { server: s });
            d.remove();
            q<HTMLTextAreaElement>("#aiPaste")!.value = "";
            H.toast(`${p.name} added: ${p.tools.length} tool${p.tools.length === 1 ? "" : "s"}`);
            void drawTools();
          } catch (e) { o.className = "ai-out bad"; o.textContent = String(e); yes.disabled = false; yes.textContent = "Try again"; }
        };
      });
    };
    q("#aiRead")!.onclick = async () => {
      try { offer(await invoke<Server[]>("plugs_read", { text: q<HTMLTextAreaElement>("#aiPaste")!.value })); }
      catch (e) { q("#aiNew")!.innerHTML = ""; tOut(String(e), "bad"); }
    };
    void drawTools();

    // ---- what comes back
    let first = true;
    offs.push(onAiCfg((c) => {
      // the first answer is the real one (before it, everything reads as off)
      if (first) { first = false; return; }
      cfg = c;
      drawSwitches();
      for (const r of ROLES) if (!draft[r.id]) drawRole(r);
    }));
    void emit("ai:get");
    const on = <T>(ev: string, f: (p: T) => void) => listen<T>(ev, (e) => f(e.payload)).then((u) => offs.push(u));
    void on<DlState>("ai:dl", (p) => { dl = p; drawStatus(); drawDownloads(); drawCards(); });
    void on<{ role: Role; ok: boolean; ms?: number; text?: string; sees?: boolean; cloud?: boolean; error?: string }>("ai:tested", (t) => {
      if (t.ok) out(t.role, `Works · ${((t.ms ?? 0) / 1000).toFixed(1)} s${t.sees === true ? " · sees pictures" : t.sees === false && t.role !== "embed" ? " · can't see pictures" : ""}${t.cloud ? " · cloud" : ""}`, "ok");
      else out(t.role, t.error ?? "It didn't answer", "bad");
    });
    void on<{ role: Role; error: string | null }>("ai:key-saved", (k) => { if (k.error) out(k.role, `The key wasn't saved: ${k.error}`, "bad"); });
    void on<{ id: string; error: string | null }>("ai:dl-removed", (r) => H.toast(r.error ? r.error : "Removed"));
    void emit("ai:dl-get");
    return () => offs.forEach((f) => f());
  },
};
