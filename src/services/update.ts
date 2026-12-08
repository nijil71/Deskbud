// Update checks. Two sources, checked in this order:
//  1. Local (developers): `npm run release` builds a new installer into <project>/releases. The buddy
//     finds it (src-tauri/src/update.rs) and offers an "Update" button that installs it and relaunches.
//  2. GitHub Releases (everyone else): about twice a day the buddy asks GitHub for the latest release.
//     With "Install updates automatically" (Settings → App, on by default) the new installer is
//     downloaded in the background and checked against the release's SHA256SUMS.txt; it runs the
//     next time you step away (or when you click "Update now"), and he's back a few seconds later.
//     Copies that can't update themselves (MSI installs) and people who switched it off get a
//     "Download" button that opens the release page instead. Turn checks off in Settings → App.
import { PRIO } from "../ui/prio.ts";
import { invoke } from "@tauri-apps/api/core";
import { getVersion } from "@tauri-apps/api/app";
import type { Buddy } from "../buddy/buddy";
import type { Overlay } from "../ui/overlay";
import { flushBeforeQuit } from "./session";
import { loadSettings, store } from "../shared/settings";
import { isNewer } from "../shared/version";

/** The GitHub repository releases are published to. */
export const REPO = "nijil71/Deskbud";

interface LocalUpdate { version: string; current: string; path: string }
interface RemoteUpdate { version: string; current: string; url: string }
interface Ready { version: string; current: string; path: string; url: string }
/** what the rest of the app knows: are you away (a good moment to restart), or busy (a call, a focus round)? */
export type When = () => { away: boolean; busy: boolean };

const esc = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
const LATER_MS = 4 * 3600_000;
const GITHUB_EVERY_MS = 12 * 3600_000;
const FETCH_RETRY_MS = 3600_000;

let offered = "";                            // version currently shown in a bubble
const snoozed: Record<string, number> = {};  // version → don't ask again until
let ghChecked = 0;                           // last GitHub request (epoch ms)
let ghFound: RemoteUpdate | null = null;     // its answer, reused between requests
let ready: Ready | null = null;              // downloaded and checked, waiting for a good moment
let fetching = false;
let fetchFailed: { version: string; at: number; error: string } | null = null;
let selfUpdate: boolean | null = null;       // per-user install made by the setup .exe?
let installing = false;

async function localUpdate(): Promise<LocalUpdate | null> {
  try { return await invoke<LocalUpdate | null>("local_update"); }
  catch (e) { console.warn("local update check", e); return null; }
}

async function githubUpdate(force: boolean): Promise<RemoteUpdate | null> {
  if (!force && Date.now() - ghChecked < GITHUB_EVERY_MS) return ghFound;
  ghChecked = Date.now();
  try {
    const r = await fetch(`https://api.github.com/repos/${REPO}/releases/latest`, { headers: { Accept: "application/vnd.github+json" } });
    if (!r.ok) return (ghFound = null); // 404 = no releases yet
    const rel = await r.json();
    const version = String(rel.tag_name ?? "").replace(/^v/, "");
    const current = await getVersion();
    ghFound = isNewer(version, current) ? { version, current, url: String(rel.html_url) } : null;
  } catch (e) {
    console.warn("github update check", e); // offline: try again next time
    ghChecked = 0;
  }
  return ghFound;
}

async function canSelfUpdate() {
  if (selfUpdate === null) selfUpdate = await invoke<boolean>("update_can_install").catch(() => false);
  return selfUpdate;
}

/** Download the release's installer in the background (once; failures retry after an hour). */
async function prepare(u: RemoteUpdate, manual: boolean): Promise<Ready | null> {
  if (ready?.version === u.version) return ready;
  if (fetching) return null;
  if (!manual && fetchFailed?.version === u.version && Date.now() - fetchFailed.at < FETCH_RETRY_MS) return null;
  fetching = true;
  try {
    const path = await invoke<string>("update_fetch", { version: u.version });
    fetchFailed = null;
    return (ready = { ...u, path });
  } catch (e) {
    console.warn("update download", e);
    fetchFailed = { version: u.version, at: Date.now(), error: String(e) };
    return null;
  } finally { fetching = false; }
}

export async function checkForUpdate(b: Buddy, ui: Overlay, manual = false) {
  const local = await localUpdate();
  const settings = await loadSettings();
  const remote = local ? null : (manual || settings.updates.check) ? await githubUpdate(manual) : null;
  const u = local ?? remote;
  if (!u) { if (manual) ui.say("I'm the newest version ✓", { ms: 2500 }); return; }

  // from GitHub, installing by itself: fetch it quietly, then tell you once it's ready
  if (remote && settings.updates.auto && await canSelfUpdate()) {
    if (manual) ui.say(`Getting v${esc(remote.version)}…`, { ms: 4000 });
    const r = await prepare(remote, manual);
    if (r) {
      if (manual || offered !== r.version) announceReady(b, ui, r);
      return;
    }
    if (!manual && fetchFailed?.version !== remote.version) return; // still downloading
    // the download failed: fall back to the release page below
  }

  if (!manual && ((snoozed[u.version] ?? 0) > Date.now() || offered === u.version)) return;
  if (!manual && b.priority >= 3) return; // busy with something important; next check will offer

  offered = u.version;
  const later = { label: "Later", fn: () => { snoozed[u.version] = Date.now() + LATER_MS; offered = ""; } };
  b.play("holdSign", { text: `v${u.version}!`, dur: 4 }, { force: true });
  if (local) {
    ui.say(`🎁 <b>Update available: v${esc(local.version)}</b><br><small>You're on v${esc(local.current)}. Takes a few seconds, then I'll be right back.</small>`, {
      html: true, ms: 0, key: "!update", prio: PRIO.low,
      buttons: [{ label: "Update", primary: true, fn: () => void install(b, ui, local) }, later],
    });
  } else if (remote) {
    const why = fetchFailed?.version === remote.version ? `I couldn't download it myself (${esc(fetchFailed.error).slice(0, 90)}). ` : "";
    ui.say(`🎁 <b>New version: v${esc(remote.version)}</b><br><small>You're on v${esc(remote.current)}. ${why}Download the installer and run it; your settings and notes are kept.</small>`, {
      html: true, ms: 0, key: "!update", prio: PRIO.low,
      buttons: [{ label: "Download", primary: true, fn: () => { offered = ""; void invoke("shell_open", { target: remote.url }); } }, later],
    });
  }
}

function announceReady(b: Buddy, ui: Overlay, r: Ready) {
  if (b.priority >= 3) return; // next check
  offered = r.version;
  b.play("holdSign", { text: `v${r.version}!`, dur: 4 }, { force: true });
  ui.say(`🎁 <b>v${esc(r.version)} is ready</b><br><small>I'll install it next time you step away. It takes a few seconds and I'll be right back, with your settings and notes.</small>`, {
    html: true, ms: 0, key: "!update", prio: PRIO.low,
    buttons: [
      { label: "Update now", primary: true, fn: () => void installReady(b, ui, true) },
      { label: "What's new", fn: () => void invoke("shell_open", { target: r.url }) },
      { label: "OK", fn: () => {} },
    ],
  });
}

async function installReady(b: Buddy, ui: Overlay, manual: boolean) {
  const r = ready;
  if (!r || installing) return;
  installing = true;
  if (manual) b.play("wave", { text: `Updating to v${r.version}… brb 👋` }, { force: true });
  await flushBeforeQuit(); // short-term memory: a running focus timer, today's tracking
  try { await invoke("update_install", { path: r.path, version: r.version }); }
  catch (e) {
    installing = false;
    ready = null; offered = "";
    if (manual) ui.say(`Update failed 😕<br><small>${esc(String(e)).slice(0, 140)}</small>`, { html: true, ms: 6000 });
  }
}

async function install(b: Buddy, ui: Overlay, u: LocalUpdate) {
  b.play("wave", { text: `Updating to v${u.version}… brb 👋` }, { force: true });
  await flushBeforeQuit(); // save short-term memory before the installer closes us
  try { await invoke("install_local_update", { path: u.path }); }
  catch (e) {
    offered = "";
    ui.say(`Update failed 😕<br><small>${esc(String(e)).slice(0, 140)}</small>`, { html: true, ms: 6000 });
  }
}

/** After an update: say so once, with a link to what changed. */
async function afterUpdate(b: Buddy, ui: Overlay) {
  const st = await store();
  const now = await getVersion();
  const before = await st.get<string>("lastVersion");
  if (before === now) return;
  await st.set("lastVersion", now);
  await st.save();
  if (!before || !isNewer(now, before) || /-test\./.test(now)) return; // first run, a downgrade, or a local test build
  setTimeout(() => {
    b.play("celebrate", undefined, { force: true });
    ui.say(`✨ <b>I updated myself to v${esc(now)}</b>`, {
      html: true, ms: 12_000, prio: PRIO.low, once: true,
      buttons: [{ label: "What's new", primary: true, fn: () => void invoke("shell_open", { target: `https://github.com/${REPO}/releases/tag/v${now}` }) }, { label: "OK", fn: () => {} }],
    });
  }, 6000);
}

/** Check shortly after start, then every 2 minutes (the local check is just a folder listing;
 *  GitHub is asked at most every 12 hours). A downloaded update installs once you've stepped away. */
export function startUpdateChecks(b: Buddy, ui: Overlay, when: When) {
  if (import.meta.env.DEV) return; // `tauri dev` isn't installed; nothing to update
  void afterUpdate(b, ui).catch(() => {});
  setTimeout(() => void checkForUpdate(b, ui), 20_000);
  setInterval(() => void checkForUpdate(b, ui), 2 * 60_000);
  setInterval(() => {
    if (!ready) return;
    const w = when();
    if (w.away && !w.busy && b.priority < 3) void installReady(b, ui, false);
  }, 30_000);
}
