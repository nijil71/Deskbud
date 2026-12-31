// Update checks. Two sources, checked in this order:
//  1. Local (developers): `npm run release` builds a new installer into <project>/releases. The buddy
//     finds it (src-tauri/src/update.rs) and offers an "Update" button that installs it and relaunches.
//  2. GitHub Releases (everyone else): about twice a day the buddy asks GitHub for the latest release.
//     With "Install updates automatically" (Settings → Him → Updates, on by default) the new installer is
//     downloaded in the background and checked against the release's SHA256SUMS.txt; it runs the
//     next time you step away, and he's back a few seconds later. He doesn't mention it: a row in the
//     right-click menu ("Update Deskbud · v2.1") does it at once if you want it sooner.
//     Copies that can't update themselves (MSI installs) and people who switched it off hear about a
//     version once, in a bubble that goes by itself; after that it's the same row in the menu, which
//     opens the release page. Turn checks off in Settings → Him → Updates.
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
const GITHUB_EVERY_MS = 12 * 3600_000;
const FETCH_RETRY_MS = 3600_000;

/** the version he has told you about: once each, also after a restart */
const TOLD_KEY = "deskbud.updateTold";
let waiting: { local: LocalUpdate | null; remote: RemoteUpdate | null } | null = null; // for the menu's row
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
  waiting = u ? { local, remote } : null;
  if (!u) { if (manual) ui.say("I'm the newest version ✓", { ms: 2500 }); return; }

  // from GitHub, installing by itself: fetch it quietly; it goes in when you step away
  if (remote && settings.updates.auto && await canSelfUpdate()) {
    if (manual) ui.say(`Getting v${remote.version}…`, { ms: 4000 });
    const r = await prepare(remote, manual);
    if (r && manual) sayReady(b, ui, r);
    if (r || (!manual && fetchFailed?.version !== remote.version)) return; // ready, or still downloading
    // the download failed: fall back to the release page below
  }

  if (!manual) {
    if (localStorage.getItem(TOLD_KEY) === u.version) return;
    if (ui.bubbleVisible || b.priority >= 2) return; // not over something else; the next check is soon
    localStorage.setItem(TOLD_KEY, u.version);
  }
  const why = remote && fetchFailed?.version === remote.version ? `I couldn't download it myself (${esc(fetchFailed.error).slice(0, 90)}). ` : "";
  ui.say(`<b class="b-title">Deskbud v${esc(u.version)} is out</b><small>${local ? "It takes a few seconds." : `${why}Your settings and notes are kept.`}${manual ? "" : " It's in my right-click menu too."}</small>`, {
    html: true, ms: manual ? 0 : 12_000, key: "!update", prio: manual ? PRIO.you : PRIO.low, once: true,
    buttons: [{ label: local ? "Update" : "Download", primary: true, fn: () => updateWaiting(b, ui)?.fn() }],
  });
}

/** The version that's waiting, for the right-click menu: what a click does, and what the hint says. */
export function updateWaiting(b: Buddy, ui: Overlay): { version: string; fn: () => void; tip: string } | null {
  if (ready) return { version: ready.version, fn: () => void installReady(b, ui, true), tip: "It's downloaded. Click to restart into it now, or I'll do it when you step away" };
  const { local, remote } = waiting ?? {};
  if (local) return { version: local.version, fn: () => void install(b, ui, local), tip: "Click to update. It takes a few seconds" };
  if (!remote || fetching) return null;
  return { version: remote.version, fn: () => void invoke("shell_open", { target: remote.url }), tip: "Opens the download page. Your settings and notes are kept" };
}

/** You asked, and it's downloaded. */
function sayReady(b: Buddy, ui: Overlay, r: Ready) {
  ui.say(`<b class="b-title">Deskbud v${esc(r.version)} is ready</b><small>It takes a few seconds. Or I'll do it when you step away.</small>`, {
    html: true, ms: 0, key: "!update", prio: PRIO.you, once: true,
    buttons: [
      { label: "Update now", primary: true, fn: () => void installReady(b, ui, true) },
      { label: "What's new", fn: () => void invoke("shell_open", { target: r.url }) },
    ],
  });
}

async function installReady(b: Buddy, ui: Overlay, manual: boolean) {
  const r = ready;
  if (!r || installing) return;
  installing = true;
  if (manual) b.play("wave", { text: `Updating to v${r.version}… brb` }, { force: true });
  await flushBeforeQuit(); // short-term memory: a running focus timer, today's tracking
  try { await invoke("update_install", { path: r.path, version: r.version }); }
  catch (e) {
    installing = false;
    ready = null;
    if (manual) ui.say(`Update failed<br><small>${esc(String(e)).slice(0, 140)}</small>`, { html: true, ms: 6000 });
  }
}

async function install(b: Buddy, ui: Overlay, u: LocalUpdate) {
  b.play("wave", { text: `Updating to v${u.version}… brb` }, { force: true });
  await flushBeforeQuit(); // save short-term memory before the installer closes us
  try { await invoke("install_local_update", { path: u.path }); }
  catch (e) {
    ui.say(`Update failed<br><small>${esc(String(e)).slice(0, 140)}</small>`, { html: true, ms: 6000 });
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
    ui.say(`Updated to v${esc(now)}`, {
      html: true, ms: 8000, prio: PRIO.low, once: true,
      buttons: [{ label: "What's new", fn: () => void invoke("shell_open", { target: `https://github.com/${REPO}/releases/tag/v${now}` }) }, { label: "OK" }],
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
