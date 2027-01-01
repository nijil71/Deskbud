import { test } from "node:test";
import assert from "node:assert/strict";
import { emptyAutomation, automationMatches, draftForGoal, momentDetailFields, type AutomationEditorState, type AutomationShown } from "../src/panel/automation-data.ts";
import { normalizePanelTextSize } from "../src/panel/display.ts";
import { JOB_LABELS, jobIsActive, jobLabel, jobNeedsAttention } from "../src/shared/jobs.ts";

test("new automation drafts do not share mutable trigger or step state", (): void => {
  const first = emptyAutomation();
  first.when[0].only = "on weekdays";
  assert.equal(emptyAutomation().when[0].only, "");
  assert.equal(emptyAutomation().steps.length, 0);
});
test("typing a new goal retires the old reviewed draft without losing the edited rule identity", (): void => {
  const original: AutomationEditorState = { autos: [emptyAutomation()], replacing: 42, reviewed: true, sentence: "old goal" };
  const updated = draftForGoal(original, "new goal");
  assert.equal(updated.replacing, 42);
  assert.equal(updated.sentence, "new goal");
  assert.equal(updated.reviewed, false);
  assert.deepEqual(updated.autos, []);
  assert.equal(original.autos.length, 1);
  assert.equal(original.reviewed, true);
});
test("automation search checks action and trigger with case-insensitive whitespace handling", (): void => {
  const automation = { when: "When a PDF downloads", doing: "Move it to Documents" } as AutomationShown;
  assert.equal(automationMatches(automation, "  DOCUMENTS  "), true);
  assert.equal(automationMatches(automation, "pdf"), true);
  assert.equal(automationMatches(automation, "music"), false);
});
test("trigger editor shows relevant fields and preserves unusual existing details", (): void => {
  const moment = emptyAutomation().when[0];
  assert.deepEqual(momentDetailFields(moment), []);
  assert.deepEqual(momentDetailFields({ ...moment, on: "file" }), ["of", "folder"]);
  assert.deepEqual(momentDetailFields({ ...moment, on: "screen" }), ["of", "app"]);
  assert.deepEqual(momentDetailFields({ ...moment, folder: "C:\\Keep this" }), ["folder"]);
});
test("unknown display preferences fall back to comfortable text", (): void => {
  for (const value of [null, undefined, {}, "huge", 16]) assert.equal(normalizePanelTextSize(value), "comfortable");
  assert.equal(normalizePanelTextSize("compact"), "compact");
  assert.equal(normalizePanelTextSize("large"), "large");
});
test("job status vocabulary distinguishes approval, skipped and failure", (): void => {
  assert.equal(jobLabel("approval"), "Needs approval");
  assert.notEqual(JOB_LABELS.skipped, JOB_LABELS.failed);
  assert.equal(jobNeedsAttention("failed"), true);
  assert.equal(jobNeedsAttention("interrupted"), true);
  assert.equal(jobNeedsAttention("skipped"), false);
  assert.equal(jobLabel("future-status"), "Unknown status");
});
test("queued and blocked runs remain active while terminal outcomes do not", (): void => {
  for (const state of ["queued", "running", "waiting", "approval", "blocked"]) assert.equal(jobIsActive(state), true);
  for (const state of ["skipped", "failed", "succeeded", "cancelled", "interrupted"]) assert.equal(jobIsActive(state), false);
});
