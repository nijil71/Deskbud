import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { askTwice } from "../shared/sure";
import { jobIsActive, jobLabel, jobNeedsAttention } from "../shared/jobs.ts";
import { openSheet } from "./viewer";
import {
  AUTOMATION_IDEAS, AUTOMATION_TRIGGERS, MOMENT_DETAIL_LABELS, momentDetailFields, automationMatches, draftForGoal, emptyAutomation,
  type Automation, type AutomationCard, type AutomationEditorState, type AutomationMoment, type AutomationPreview, type AutomationShown, type RunEntry,
} from "./automation-data.ts";
import "./automations.css";

interface AutomationOptions { view: HTMLElement; esc: (text: string) => string; toast: (text: string) => void }
let editorState: AutomationEditorState = { autos: [], replacing: null, reviewed: false, sentence: "" };

export function mountAutomations(options: AutomationOptions): () => void {
  const { view, esc, toast } = options;
  let disposed = false;
  let generation = 0;
  let autos: AutomationShown[] = [];
  let refreshVersion = 0;
  let listFingerprint = "";
  let activeRuns = new Map<number, string>();
  let draftingGoal = false;
  const query = <ElementType extends HTMLElement>(selector: string): ElementType => view.querySelector<ElementType>(selector)!;
  view.innerHTML = `<section class="card au-new"><h3><label for="automation-goal">What would you like Deskbud to do?</label></h3>
    <form id="automation-goal-form" class="row gap"><input id="automation-goal" class="grow" maxlength="400" autocomplete="off" placeholder="When my call ends, unmute the sound"><button class="btn primary">Review goal</button></form>
    <div class="chips">${AUTOMATION_IDEAS.map((idea: string): string => `<button class="chip" data-idea="${esc(idea)}">${esc(idea)}</button>`).join("")}</div>
    <button class="btn" id="automation-create">Create with fields</button><p id="automation-message" role="status"></p><div id="automation-editor"></div></section>
    <section aria-label="Saved automations"><label for="automation-search">Find an automation</label><input id="automation-search" type="search" placeholder="Search trigger or action"><ul class="list au-list" id="automation-list"></ul></section>
    <section class="card"><div class="row gap"><h3 class="grow">Run history</h3><button class="btn" id="automation-history-clear">Clear history</button></div>
    <p class="muted">On this PC: latest 100 runs, up to 7 days, with at most 32 events per run. No message contents, file paths or action output in this journal. Clearing it leaves queued and active actions running, but removes their journal entries.</p><div id="automation-history"></div></section>
    <p class="muted">Deskbud must be open. Missed event triggers are not replayed. A scheduled action may catch up once within 2 hours (power actions: 2 minutes). Times use Windows local time. Pause stops future triggers; an action already running may finish. Sending and deleting ask each run; power actions have a 30-second cancellation countdown. Repeated failures and loops pause the automation.</p>`;
  const message = query<HTMLElement>("#automation-message");
  const goal = query<HTMLInputElement>("#automation-goal");
  goal.value = editorState.sentence;
  const report = (error: unknown): void => { message.textContent = String(error); };

  function invalidate(): void {
    ++generation;
    editorState.reviewed = false;
    query<HTMLButtonElement>("#automation-save").disabled = true;
    query<HTMLButtonElement>("#automation-preview").disabled = true;
    message.textContent = "Fields changed. Review changes before previewing or saving.";
  }

  function readFields(): Automation[] {
    return editorState.autos.map((automation: Automation, cardIndex: number): Automation => {
      const card = query<HTMLElement>(`[data-card="${cardIndex}"]`);
      const moments = automation.when.map((moment: AutomationMoment, momentIndex: number): AutomationMoment => {
        const updated = { ...moment };
        card.querySelectorAll<HTMLInputElement | HTMLSelectElement>(`[data-moment="${momentIndex}"]`).forEach((field: HTMLInputElement | HTMLSelectElement): void => {
          updated[field.dataset.field as keyof AutomationMoment] = field.value.trim();
        });
        return updated;
      });
      return { ...automation, when: moments, doing: card.querySelector<HTMLTextAreaElement>("[data-doing]")!.value.trim(), every: card.querySelector<HTMLSelectElement>("[data-repeat]")!.value === "every" };
    });
  }

  function drawEditor(): void {
    const editor = query<HTMLElement>("#automation-editor");
    if (!editorState.autos.length) { editor.innerHTML = ""; return; }
    editor.innerHTML = `<h3>${editorState.replacing ? "Edit automation" : "Review your automation"}</h3>${editorState.autos.map((automation: Automation, cardIndex: number): string => `
      <fieldset class="au-editor" data-card="${cardIndex}"><legend>Automation ${cardIndex + 1}</legend>
      ${automation.when.map((moment: AutomationMoment, momentIndex: number): string => `<fieldset class="au-trigger"><legend>${momentIndex ? "Or when" : "When"}</legend>
        <label>Trigger<select data-moment="${momentIndex}" data-field="on">${AUTOMATION_TRIGGERS.map(([value, label]: [string, string]): string => `<option value="${value}" ${moment.on === value ? "selected" : ""}>${label}</option>`).join("")}</select></label>
        <label>Only if <span class="muted">(optional)</span><input data-moment="${momentIndex}" data-field="only" value="${esc(moment.only)}" placeholder="on weekdays, on battery, or not in a call"><small>Supports days, hours, call and battery conditions. Unsupported conditions show an error.</small></label>
        <details ${momentDetailFields(moment).length ? "open" : "hidden"}><summary>Trigger details</summary><div class="au-fields">
        ${momentDetailFields(moment).map((field: keyof typeof MOMENT_DETAIL_LABELS): string => `<label>${MOMENT_DETAIL_LABELS[field].label}<input data-moment="${momentIndex}" data-field="${field}" value="${esc(moment[field])}" placeholder="${MOMENT_DETAIL_LABELS[field].placeholder}"></label>`).join("")}</div></details>
      </fieldset>`).join("")}
      <label>Do<textarea data-doing maxlength="2000" rows="2">${esc(automation.doing)}</textarea></label>
      <label>Repeat<select data-repeat><option value="every" ${automation.every ? "selected" : ""}>Every matching event</option><option value="once" ${automation.every ? "" : "selected"}>Once, then remove</option></select><small>Scheduled repetition follows the schedule you enter.</small></label></fieldset>`).join("")}
      <div class="row gap au-actions"><button class="btn" id="automation-review">Review changes</button><button class="btn" id="automation-preview" ${editorState.reviewed ? "" : "disabled"}>Preview</button><button class="btn primary" id="automation-save" ${editorState.reviewed ? "" : "disabled"}>${editorState.replacing ? "Save changes" : "Enable automation"}</button><button class="btn" id="automation-discard">Discard draft</button></div>`;
    editor.querySelectorAll<HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement>("input, select, textarea").forEach((field: HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement): void => { field.oninput = invalidate; });
    editor.querySelectorAll<HTMLSelectElement>("[data-field=on]").forEach((select: HTMLSelectElement): void => {
      function changeTrigger(): void {
        editorState.autos = readFields();
        const cardIndex = Number(select.closest<HTMLElement>("[data-card]")!.dataset.card);
        const momentIndex = Number(select.dataset.moment);
        const moment = editorState.autos[cardIndex].when[momentIndex];
        editorState.autos[cardIndex].when[momentIndex] = { on: moment.on, only: moment.only, of: "", app: "", folder: "", n: "", at: "" };
        invalidate();
        drawEditor();
        message.textContent = "Trigger changed. Its previous details were cleared; fill in the new details and review changes.";
      }
      select.onchange = changeTrigger;
    });
    query<HTMLButtonElement>("#automation-review").onclick = reviewFields;
    query<HTMLButtonElement>("#automation-preview").onclick = previewDraft;
    query<HTMLButtonElement>("#automation-save").onclick = saveDraft;
    query<HTMLButtonElement>("#automation-discard").onclick = discard;
  }

  async function reviewFields(): Promise<void> {
    const proposed = readFields();
    invalidate();
    const currentGeneration = generation;
    message.textContent = "Checking trigger, condition and action…";
    try {
      const cards: AutomationCard[] = [];
      for (const automation of proposed) {
        cards.push(await invoke<AutomationCard>("auto_review", { moments: automation.when, doing: automation.doing, every: automation.every }));
      }
      if (disposed || currentGeneration !== generation) return;
      editorState.autos = cards.map((card: AutomationCard): Automation => card.auto);
      editorState.reviewed = true;
      drawEditor();
      message.textContent = cards.map((card: AutomationCard): string => `${card.show.when}: ${card.show.doing}. ${card.show.note}`).join(" ");
      query<HTMLButtonElement>("#automation-preview").focus();
    } catch (error: unknown) { if (!disposed && currentGeneration === generation) report(error); }
  }

  function previewHtml(preview: AutomationPreview): string {
    return `<div class="au-preview"><h3>Trigger and conditions</h3>${preview.conditions.map((condition: AutomationPreview["conditions"][number]): string => `<p>${esc(condition.trigger)}${condition.folder ? `<br>Source folder: <code>${esc(condition.folder)}</code>` : ""}<br>${condition.condition ? `Only if ${esc(condition.condition)}: ${condition.passesNow ? "passes now" : "does not pass now"}` : "No additional condition"}</p>`).join("")}<h3>Planned actions</h3><ol>${preview.steps.map((step: AutomationPreview["steps"][number]): string => `<li>${esc(step.description || "Action")}${step.approval ? " — asks for approval" : ""}${step.countdown ? " — 30-second countdown" : ""}</li>`).join("")}</ol><p class="muted">${esc(preview.note)}</p></div>`;
  }

  async function previewDraft(): Promise<void> {
    const version = generation;
    try {
      const previews: AutomationPreview[] = [];
      for (const automation of editorState.autos) previews.push(await invoke<AutomationPreview>("auto_preview", { automation }));
      if (!disposed && version === generation) openSheet("Preview — no actions will run", previews.map(previewHtml).join(""), "Sample trigger only. File-dependent actions use the future matching file; no real file is selected here.");
    } catch (error: unknown) { report(error); }
  }

  function discard(): void {
    ++generation;
    editorState = { autos: [], replacing: null, reviewed: false, sentence: "" };
    goal.value = "";
    message.textContent = "Draft discarded.";
    drawEditor();
    goal.focus();
  }

  async function saveDraft(): Promise<void> {
    const currentGeneration = ++generation;
    const button = query<HTMLButtonElement>("#automation-save");
    button.disabled = true;
    try {
      await invoke("auto_save", { autos: editorState.autos, replaces: editorState.replacing });
      if (disposed || currentGeneration !== generation) return;
      discard();
      message.textContent = "Saved on this PC. Check its Enabled or Paused status below.";
      await refresh();
    } catch (error: unknown) { report(error); }
    finally { if (button.isConnected) button.disabled = false; }
  }

  async function draftGoal(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (draftingGoal) return;
    if (!goal.value.trim()) { goal.focus(); return; }
    draftingGoal = true;
    const submitButton = query<HTMLButtonElement>("#automation-goal-form button");
    submitButton.disabled = true;
    const currentGeneration = ++generation;
    editorState = draftForGoal(editorState, goal.value);
    drawEditor();
    message.textContent = "Working out your goal…";
    try {
      const result = await invoke<{ cards?: AutomationCard[]; say?: string }>("auto_draft", { text: goal.value.trim() });
      if (disposed || currentGeneration !== generation) return;
      editorState.autos = result.cards?.map((card: AutomationCard): Automation => card.auto) ?? [];
      editorState.reviewed = editorState.autos.length > 0;
      drawEditor();
      message.textContent = result.say ?? "Review each field, then preview or enable it.";
    } catch (error: unknown) { if (!disposed && currentGeneration === generation) report(error); }
    finally { draftingGoal = false; if (submitButton.isConnected) submitButton.disabled = false; }
  }

  async function runNow(automation: AutomationShown): Promise<void> {
    try {
      const review = await invoke<{ token: string; target: string | null; preview: AutomationPreview }>("auto_run_review", { id: automation.id, confirmation: null });
      if (disposed) return;
      const dialog = openSheet("Run now — real actions", `<div class="au-preview"><p>This runs immediately, even if paused, and bypasses the schedule and conditions.</p><p><b>Selected source:</b> ${review.target ? `<code>${esc(review.target)}</code>` : "No event file or message. Actions use their saved targets."}</p>${previewHtml(review.preview)}</div>`, `<span role="status" class="sheet-say"></span><button class="btn primary" data-confirm-run>Run actions now</button>`);
      const confirm = dialog.querySelector<HTMLButtonElement>("[data-confirm-run]")!;
      async function confirmRun(): Promise<void> {
        confirm.disabled = true;
        try {
          await invoke("auto_run_review", { id: automation.id, confirmation: review.token });
          dialog.close();
          toast("Queued. Follow progress in Run history.");
          await refresh();
        } catch (error: unknown) { dialog.querySelector<HTMLElement>(".sheet-say")!.textContent = String(error); confirm.disabled = false; }
      }
      confirm.onclick = confirmRun;
    } catch (error: unknown) { report(error); }
  }

  function editAutomation(automation: AutomationShown): void {
    ++generation;
    editorState = { autos: [structuredClone(automation.raw)], replacing: automation.id, reviewed: true, sentence: automation.said };
    goal.value = automation.said;
    drawEditor();
    message.textContent = "Edit the fields, then review changes. Saving preserves its enabled or paused state.";
    const editor = query<HTMLElement>("#automation-editor");
    view.scrollTo({ top: view.scrollTop + editor.getBoundingClientRect().top - view.getBoundingClientRect().top });
    query<HTMLSelectElement>("#automation-editor select").focus({ preventScroll: true });
  }

  function drawList(): void {
    const filtered = autos.filter((automation: AutomationShown): boolean => automationMatches(automation, query<HTMLInputElement>("#automation-search").value));
    const activeElement = document.activeElement as HTMLElement | null;
    const focusedRowId = activeElement?.closest<HTMLElement>("[data-automation]")?.dataset.automation;
    const focusedAction = activeElement ? ["data-enabled", "data-preview", "data-run", "data-edit", "data-delete"].find((attribute: string): boolean => activeElement.hasAttribute(attribute)) : undefined;
    query<HTMLElement>("#automation-list").innerHTML = filtered.length ? filtered.map((automation: AutomationShown): string => `<li data-automation="${automation.id}" class="${automation.on ? "" : "off"}"><span class="grow"><b>${esc(automation.when)}</b><span class="au-do">${esc(automation.doing)}</span><small>${!automation.every && activeRuns.has(automation.id) ? "One-time run in progress" : automation.on ? "Enabled" : "Paused"} · ${automation.every ? "Repeating" : "Once"}${activeRuns.has(automation.id) ? ` · ${esc(jobLabel(activeRuns.get(automation.id)!))}` : ""}${automation.next && automation.on ? ` · Next: ${esc(new Date(automation.next * 1000).toLocaleString())}` : ""}</small>${automation.note ? `<p class="muted">${esc(automation.note)}</p>` : ""}${automation.last ? `<p class="${automation.last.ok ? "muted" : "au-bad"}">Last result: ${esc(automation.last.text)}</p>` : ""}</span><span class="au-foot"><label class="switch"><input data-enabled type="checkbox" ${automation.on ? "checked" : ""} aria-label="Enable ${esc(automation.when)}"><i></i></label><button class="btn" data-preview>Preview</button><button class="btn" data-run>Run now</button><button class="btn" data-edit>Edit</button><button class="btn" data-delete>Delete</button></span></li>`).join("") : `<li>No matching automations. Create one above.</li>`;
    query<HTMLElement>("#automation-list").querySelectorAll<HTMLElement>("[data-automation]").forEach((row: HTMLElement): void => {
      const automation = autos.find((candidate: AutomationShown): boolean => candidate.id === Number(row.dataset.automation))!;
      const toggle = row.querySelector<HTMLInputElement>("[data-enabled]")!;
      async function toggleEnabled(): Promise<void> {
        toggle.disabled = true;
        try { await invoke("auto_set", { id: automation.id, on: toggle.checked }); await refresh(); }
        catch (error: unknown) { toggle.checked = automation.on; report(error); }
        finally { toggle.disabled = false; }
      }
      function edit(): void { editAutomation(automation); }
      async function previewSaved(): Promise<void> { try { const preview = await invoke<AutomationPreview>("auto_preview", { automation: automation.raw }); if (!disposed) openSheet("Preview — no actions will run", previewHtml(preview), "Sample trigger only. Nothing was executed."); } catch (error: unknown) { report(error); } }
      async function runSaved(): Promise<void> { await runNow(automation); }
      async function deleteSaved(): Promise<void> { try { await invoke("auto_delete", { id: automation.id }); await refresh(); } catch (error: unknown) { report(error); } }
      toggle.onchange = toggleEnabled;
      row.querySelector<HTMLButtonElement>("[data-edit]")!.onclick = edit;
      row.querySelector<HTMLButtonElement>("[data-preview]")!.onclick = previewSaved;
      row.querySelector<HTMLButtonElement>("[data-run]")!.onclick = runSaved;
      askTwice(row.querySelector<HTMLButtonElement>("[data-delete]")!, "Delete automation?", deleteSaved);
    });
    if (focusedRowId && focusedAction) view.querySelector<HTMLElement>(`[data-automation="${focusedRowId}"] [${focusedAction}]`)?.focus({ preventScroll: true });
  }

  async function refresh(): Promise<void> {
    const version = ++refreshVersion;
    try {
      const [list, history] = await Promise.all([invoke<{ autos: AutomationShown[]; edit: string }>("auto_list"), invoke<RunEntry[]>("auto_history", { clear: false })]);
      if (disposed || version !== refreshVersion) return;
      autos = list.autos;
      activeRuns = new Map<number, string>();
      for (const entry of history) { if (jobIsActive(entry.state) && !activeRuns.has(entry.automation)) activeRuns.set(entry.automation, entry.state); }
      const fingerprint = JSON.stringify({ autos, active: [...activeRuns] });
      if (listFingerprint !== fingerprint) { listFingerprint = fingerprint; drawList(); }
      if (list.edit) { goal.value = list.edit; editorState.sentence = list.edit; goal.focus(); }
      const openRuns = new Set(Array.from(view.querySelectorAll<HTMLDetailsElement>("[data-run-id][open]"), (details: HTMLDetailsElement): string => details.dataset.runId!));
      query<HTMLElement>("#automation-history").innerHTML = history.length ? history.map((entry: RunEntry): string => `<details class="au-run" data-run-id="${entry.id}" ${openRuns.has(String(entry.id)) ? "open" : ""}><summary><b class="${jobNeedsAttention(entry.state) ? "au-bad" : ""}">${esc(jobLabel(entry.state))}</b> · ${esc(new Date(entry.at * 1000).toLocaleString())} · ${esc(autos.find((automation: AutomationShown): boolean => automation.id === entry.automation)?.when ?? `Removed automation ${entry.automation}`)}</summary>${autos.some((automation: AutomationShown): boolean => automation.id === entry.automation) ? `<button class="btn" data-history-edit="${entry.automation}">Inspect automation</button>` : ""}<ol>${entry.events.map((event: string): string => `<li>${esc(event)}</li>`).join("")}</ol></details>`).join("") : "<p class=\"muted\">No runs yet. Preview a draft safely, or review Run now for a saved automation.</p>";
      view.querySelectorAll<HTMLButtonElement>("[data-history-edit]").forEach((button: HTMLButtonElement): void => {
        function inspect(): void {
          const automation = autos.find((candidate: AutomationShown): boolean => candidate.id === Number(button.dataset.historyEdit));
          if (automation) editAutomation(automation);
        }
        button.onclick = inspect;
      });
    } catch (error: unknown) { if (!disposed && version === refreshVersion) report(error); }
  }

  function create(): void { ++generation; editorState = { autos: [emptyAutomation()], replacing: null, reviewed: false, sentence: "" }; goal.value = ""; drawEditor(); }
  function updateGoal(): void {
    ++generation;
    const hadDraft = editorState.autos.length > 0;
    editorState = draftForGoal(editorState, goal.value);
    if (hadDraft) drawEditor();
    if (hadDraft || draftingGoal) message.textContent = "Goal changed. Review it to create a new draft before saving.";
  }
  query<HTMLFormElement>("#automation-goal-form").onsubmit = draftGoal;
  goal.oninput = updateGoal;
  query<HTMLButtonElement>("#automation-create").onclick = create;
  query<HTMLInputElement>("#automation-search").oninput = drawList;
  view.querySelectorAll<HTMLButtonElement>("[data-idea]").forEach((button: HTMLButtonElement): void => {
    function chooseIdea(): void { editorState.replacing = null; goal.value = button.dataset.idea ?? ""; updateGoal(); goal.focus(); }
    button.onclick = chooseIdea;
  });
  async function clearHistory(): Promise<void> { try { await invoke("auto_history", { clear: true }); await refresh(); } catch (error: unknown) { report(error); } }
  askTwice(query<HTMLButtonElement>("#automation-history-clear"), "Clear run history?", clearHistory);
  drawEditor();
  let unlisten: (() => void) | null = null;
  void listen("auto:changed", refresh).then((stop: () => void): void => { if (disposed) stop(); else unlisten = stop; }).catch(report);
  void refresh();
  function dispose(): void {
    disposed = true;
    ++generation;
    if (editorState.autos.length && query<HTMLElement>("#automation-editor")?.isConnected) {
      editorState.autos = readFields();
    }
    unlisten?.();
  }
  return dispose;
}
