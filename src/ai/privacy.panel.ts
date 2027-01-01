import { invoke } from "@tauri-apps/api/core";
import { emit } from "@tauri-apps/api/event";
import { onAiCfg, setAi, type AiCfg, type Choice, type Role } from "./aicfg";
import { providerDisclosure } from "./modelmanager.ts";
import { loadSettings, onSettings, patchSettings, type Settings } from "../shared/settings";
import { jobLabel } from "../shared/jobs.ts";
import { askTwice } from "../shared/sure";
import type { Helpers } from "./ai.panel";
import "./privacy.css";

interface IndexStatus {
  state: string; reason: string; paused: boolean; enabled: boolean; indexed: number; failed: number; queued: number;
  waitingVectors: number; lastScan: number; roots: { name: string; path: string }[]; excludedFolders: string[]; projectMarkers: string[]; path: string;
}
interface ToolServer { id: number; name: string; on: boolean; tools: { name: string }[] }
interface PhoneStatus { linked: boolean; chat?: number; bot?: string }

const LOCAL_PROVIDER_DISCLOSURE = "Runs on this PC using a local model.";

function modelDestination(choice: Choice, role: Role): string {
  return choice.kind === "default" || choice.kind === "file" ? LOCAL_PROVIDER_DISCLOSURE : providerDisclosure(choice, role);
}

const PRIVACY_GROUP = {
  id: "privacy", label: "Privacy and data", icon: "eye",
  about: "See what is enabled, where data goes and how to stop it.",
  html(_helpers: Helpers): string {
    return `<section class="card"><h3>Access and data</h3><p class="muted">These are Deskbud settings, not proof that Windows has granted access. Last-use timestamps are not recorded. Turning a feature off does not erase data already saved or sent.</p><div id="privacy-access">Loading settings…</div><p id="privacy-message" role="status"></p></section>
      <section class="card"><div class="row gap"><h3 class="grow">Find anything index</h3><button class="btn" id="index-refresh">Refresh</button></div><div id="index-status">Loading index status…</div>
      <p class="muted">The index keeps extracted text, image captions and search vectors on this PC until rebuilt or deleted. Reading files may send their content to the Brain provider and extracted text to the Search provider configured in AI settings.</p>
      <div class="row gap privacy-actions"><button class="btn" id="index-toggle">Pause indexing</button><button class="btn" id="index-rebuild">Rebuild index</button><button class="btn" id="index-delete">Delete index and pause</button></div><p id="index-message" role="status"></p></section>
      <section class="card"><h3>Manage saved data</h3><p class="muted">Recent clipboard history: 30 items in memory. Pinned clips remain across restarts. Capture Studio keeps up to 24 encrypted captures when enabled; turning it off deletes that capture history. Automation run history keeps up to 100 runs for 7 days. Original files and downloaded models are kept separately.</p>
      <div class="row gap privacy-actions"><button class="btn" data-privacy-page="clipboard">Clipboard and pinned clips</button><button class="btn" data-privacy-page="automations">Automations and history</button><button class="btn" data-privacy-page="settings:ai">Models and tool permissions</button><button class="btn" data-privacy-page="settings:phone">Phone connection</button></div></section>`;
  },
  bind(view: HTMLElement, helpers: Helpers): () => void {
    let disposed = false;
    let settings: Settings | null = null;
    let configuration: AiCfg | null = null;
    let index: IndexStatus | null = null;
    let indexFingerprint = "";
    let tools: ToolServer[] | null = null;
    let phone: PhoneStatus | null = null;
    let screenAutomations: number | null = null;
    let accessLoaded = false;
    const query = <ElementType extends HTMLElement>(selector: string): ElementType => view.querySelector<ElementType>(selector)!;
    const { esc } = helpers;

    function accessRow(options: { label: string; state: string; description: string; control: string }): string {
      const { label, state, description, control } = options;
      return `<div class="privacy-row"><div><h4>${esc(label)} <small>${esc(state)}</small></h4><p>${esc(description)}</p></div>${control}</div>`;
    }
    function drawAccess(): void {
      if (disposed || !settings || !configuration) return;
      const microphone = configuration.on && configuration.talk;
      const aiData = modelDestination(configuration.models.brain, "brain");
      const searchData = modelDestination(configuration.models.embed, "embed");
      const writingData = modelDestination(configuration.models.writing, "writing");
      query<HTMLElement>("#privacy-access").innerHTML =
        accessRow({ label: "Microphone", state: microphone ? "Voice commands enabled" : "Voice commands off", description: "Voice commands listen on this PC. Windows microphone permission is managed separately; call detection checks whether an app is using the microphone.", control: `<button class="btn" data-disable="talk" ${microphone ? "" : "disabled"}>Turn voice off</button>` }) +
        accessRow({ label: "Screen and captures", state: screenAutomations === null ? "Automation status unavailable" : `${screenAutomations} screen-text automation(s); capture history ${settings.keepSnips ? "on" : "off"}`, description: "OCR uses the screen when requested or by an enabled screen-text automation. Capture history stays encrypted on this PC. AI actions on captures use your chosen provider.", control: `<div class="privacy-actions"><button class="btn" data-stop-screen ${screenAutomations ? "" : "disabled"}>Pause screen automations</button><button class="btn" data-stop-captures ${settings.keepSnips ? "" : "disabled"}>Delete history and stop saving</button></div>` }) +
        accessRow({ label: "Clipboard", state: `Recent history active; smart hints ${settings.smartClip ? "on" : "off"}`, description: "Recent copies stay in memory; pinned copies are saved locally. Password-manager and secret-looking copies are filtered. Smart hints can be turned off; this does not stop clipboard history or clipboard-triggered automations.", control: `<button class="btn" data-stop-hints ${settings.smartClip ? "" : "disabled"}>Turn hints off</button>` }) +
        accessRow({ label: "Files and activity", state: `Semantic search ${configuration.on && configuration.find ? "on" : "off"}; activity diary ${settings.activity.on ? "on" : "off"}`, description: "Search reads the folders listed below. Tidy and file tools run when asked. Activity logs stay on this PC until cleared from My day. Turning off search retains its index.", control: `<div class="privacy-actions"><button class="btn" data-disable="find" ${configuration.find ? "" : "disabled"}>Turn search off</button><button class="btn" data-stop-activity ${settings.activity.on ? "" : "disabled"}>Turn diary off</button></div>` }) +
        accessRow({ label: "AI data destinations", state: configuration.on ? "AI enabled" : "AI off", description: `Writing: ${writingData} Files and phone: ${aiData} Search: ${searchData} Provider retention depends on that service; changing providers cannot delete data already sent.`, control: `<button class="btn" data-disable="on" ${configuration.on ? "" : "disabled"}>Turn AI off</button>` }) +
        accessRow({ label: "Network services", state: `News ${settings.news.on ? "on" : "off"}; weather ${settings.weather.lat !== null ? "configured" : "unset"}; GitHub alerts ${settings.github.on ? "on" : "off"}; update checks ${settings.updates.check ? "on" : "off"}; lyrics ${settings.singAlong ? "on" : "off"}`, description: "News, weather, GitHub alerts, release checks and optional lyrics contact their respective services independently of AI. Weather uses your configured location; lyrics lookups send the song title and artist. Already-sent data follows each service's policy. This control stops these optional services and clears the saved weather location; it does not disconnect Telegram, providers or external tools.", control: `<button class="btn" data-stop-services>Turn these services off</button>` }) +
        accessRow({ label: "Phone", state: phone === null ? "Connection status unavailable" : phone.linked || phone.chat ? "Telegram linked" : "Not linked", description: "Phone messages, files and alerts travel through Telegram. The optional phone AI assistant uses the Brain provider. Unlinking stops future phone access; it does not remove Telegram messages.", control: `<button class="btn" data-privacy-page="settings:phone">Manage or unlink</button>` }) +
        accessRow({ label: "External tools", state: tools === null ? "Status unavailable" : `${tools.filter((tool: ToolServer): boolean => tool.on).length} enabled server(s)`, description: tools?.length ? tools.map((tool: ToolServer): string => `${tool.name}: ${tool.on ? "enabled" : "off"}, ${tool.tools.length} tools`).join("; ") + ". Tool processes can access what their configuration permits; their own storage and network policies apply." : "No tool status available, or no external tools configured. Manage individual servers and their access in AI settings.", control: `<button class="btn" data-privacy-page="settings:ai">Manage tools</button>` });
      query<HTMLElement>("#privacy-access").querySelectorAll<HTMLButtonElement>("[data-disable]").forEach((button: HTMLButtonElement): void => {
        function disableFeature(): void { const feature = button.dataset.disable as "on" | "talk" | "find"; setAi({ [feature]: false }); query<HTMLElement>("#privacy-message").textContent = "Requested. The status updates when Deskbud confirms its settings."; }
        button.onclick = disableFeature;
      });
      async function stopCaptures(): Promise<void> { await changeSettings("captures"); }
      async function stopHints(): Promise<void> { await changeSettings("hints"); }
      async function stopActivity(): Promise<void> { await changeSettings("activity"); }
      async function stopServices(): Promise<void> { await changeSettings("services"); }
      async function stopScreen(): Promise<void> { try { await invoke("auto_screen_access", { pause: true }); screenAutomations = 0; drawAccess(); } catch (error: unknown) { query<HTMLElement>("#privacy-message").textContent = String(error); } }
      askTwice(query<HTMLButtonElement>("[data-stop-captures]"), "Delete saved captures?", stopCaptures);
      query<HTMLButtonElement>("[data-stop-hints]").onclick = stopHints;
      query<HTMLButtonElement>("[data-stop-activity]").onclick = stopActivity;
      askTwice(query<HTMLButtonElement>("[data-stop-services]"), "Turn off and clear location?", stopServices);
      query<HTMLButtonElement>("[data-stop-screen]").onclick = stopScreen;
      bindLinks();
    }

    async function changeSettings(kind: "captures" | "hints" | "activity" | "services"): Promise<void> {
      try {
        settings = await patchSettings((current: Settings): void => {
          if (kind === "captures") current.keepSnips = false;
          if (kind === "hints") current.smartClip = false;
          if (kind === "activity") current.activity.on = false;
          if (kind === "services") {
            current.news.on = false;
            current.github.on = false;
            current.updates.check = false;
            current.updates.auto = false;
            current.singAlong = false;
            current.weather = { ...current.weather, city: "", lat: null, lon: null };
          }
        });
        drawAccess();
      } catch (error: unknown) { query<HTMLElement>("#privacy-message").textContent = String(error); }
    }

    function bindLinks(): void {
      view.querySelectorAll<HTMLButtonElement>("[data-privacy-page]").forEach((button: HTMLButtonElement): void => {
        function openPage(): void { void emit("tab", button.dataset.privacyPage); }
        button.onclick = openPage;
      });
    }

    async function refreshIndex(): Promise<void> {
      try {
        const result = await invoke<IndexStatus>("index_status");
        if (disposed) return;
        index = result;
        const fingerprint = JSON.stringify(result);
        if (indexFingerprint === fingerprint) return;
        indexFingerprint = fingerprint;
        const detailsOpen = query<HTMLElement>("#index-status").querySelector("details")?.open ?? false;
        query<HTMLElement>("#index-status").innerHTML = `<p><b>${esc(jobLabel(result.state))}</b> · ${esc(result.reason)}</p><dl class="index-counts"><div><dt>Indexed</dt><dd>${result.indexed}</dd></div><div><dt>Queued</dt><dd>${result.queued}</dd></div><div><dt>Failed</dt><dd>${result.failed}</dd></div><div><dt>Need vectors</dt><dd>${result.waitingVectors}</dd></div></dl><p>Last scan: ${result.lastScan ? esc(new Date(result.lastScan * 1000).toLocaleString()) : "Not scanned yet"}</p><details ${detailsOpen ? "open" : ""}><summary>Included folders and exclusions</summary><ul>${result.roots.map((root: IndexStatus["roots"][number]): string => `<li><b>${esc(root.name)}</b>: <code>${esc(root.path)}</code></li>`).join("")}</ul><p>Excludes hidden folders, online-only files, likely secrets, code projects and these folders: ${esc(result.excludedFolders.join(", "))}. Project markers: ${esc(result.projectMarkers.join(", "))}. Scans up to 4 levels and 40,000 entries; pictures wait for a vision-capable provider.</p><p>Stored at <code>${esc(result.path)}</code></p></details>`;
        query<HTMLButtonElement>("#index-toggle").textContent = result.paused ? "Resume indexing" : "Pause indexing";
      } catch (error: unknown) { indexFingerprint = ""; if (!disposed) query<HTMLElement>("#index-status").textContent = `Status unavailable: ${String(error)}`; }
    }
    async function controlIndex(action: string): Promise<void> {
      query<HTMLElement>("#index-message").textContent = "Updating index…";
      try {
        await invoke("index_control", { action });
        if (disposed) return;
        query<HTMLElement>("#index-message").textContent = action === "delete" ? "Cached index deleted; indexing paused. Originals and models are kept." : action === "rebuild" ? "Cached index cleared. Rebuild waits for Find anything to be enabled and a suitable idle period." : "Index preference saved. Work already sent to a provider cannot be recalled; its late result will be discarded.";
        await refreshIndex();
      } catch (error: unknown) { if (!disposed) query<HTMLElement>("#index-message").textContent = String(error); }
    }
    async function toggleIndex(): Promise<void> { if (index) await controlIndex(index.paused ? "resume" : "pause"); }
    async function rebuildIndex(): Promise<void> { await controlIndex("rebuild"); }
    async function deleteIndex(): Promise<void> { await controlIndex("delete"); }
    query<HTMLButtonElement>("#index-refresh").onclick = refreshIndex;
    query<HTMLButtonElement>("#index-toggle").onclick = toggleIndex;
    askTwice(query<HTMLButtonElement>("#index-rebuild"), "Clear cache and rebuild?", rebuildIndex);
    askTwice(query<HTMLButtonElement>("#index-delete"), "Delete cached index?", deleteIndex);
    bindLinks();
    const stopAi = onAiCfg((current: AiCfg): void => { configuration = current; drawAccess(); });
    let stopSettings: (() => void) | null = null;
    void onSettings((current: Settings): void => { settings = current; drawAccess(); }).then((unlisten: () => void): void => { if (disposed) unlisten(); else stopSettings = unlisten; });
    async function loadAccess(): Promise<void> {
      if (!settings) { const loaded = await loadSettings(); if (!settings) settings = loaded; }
      const results = await Promise.allSettled([invoke<ToolServer[]>("plugs_list"), invoke<PhoneStatus>("tg_status"), invoke<number>("auto_screen_access", { pause: false })]);
      if (disposed) return;
      const previousAccess = JSON.stringify({ tools, phone, screenAutomations });
      tools = results[0].status === "fulfilled" ? results[0].value : null;
      phone = results[1].status === "fulfilled" ? results[1].value : null;
      screenAutomations = results[2].status === "fulfilled" ? results[2].value : null;
      if (!accessLoaded || previousAccess !== JSON.stringify({ tools, phone, screenAutomations })) drawAccess();
      accessLoaded = true;
    }
    void loadAccess().catch((error: unknown): void => { if (!disposed) query<HTMLElement>("#privacy-access").textContent = String(error); });
    void refreshIndex();
    function refreshStatuses(): void { void refreshIndex(); void loadAccess().catch((error: unknown): void => { if (!disposed) query<HTMLElement>("#privacy-message").textContent = String(error); }); }
    const timer = window.setInterval(refreshStatuses, 10000);
    return (): void => { disposed = true; stopAi(); stopSettings?.(); window.clearInterval(timer); };
  },
};

export { PRIVACY_GROUP as group };
