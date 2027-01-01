import { test } from "node:test";
import assert from "node:assert/strict";
import { acceptModelTest, downloadLabel, downloadPercent, modelFingerprint, endpointLocation, providerDisclosure, providerLabel, readinessLabel, type ModelCheck } from "../src/ai/modelmanager.ts";
import type { AiCfg, Choice } from "../src/ai/aicfg.ts";
import type { DlState, PackSt } from "../src/ai/aiplan.ts";

const CONFIG: AiCfg = {
  on: true, writing: true, fix_in_place: false, autofix: false, tidy: false, find: false, phone: false, talk: false, prewarm: false,
  models: { writing: { kind: "default" }, brain: { kind: "default" }, embed: { kind: "default" } },
  keys: { writing: false, brain: false, embed: false },
};
const PACK: PackSt = { id: "mind", title: "Deskbud Mind", source: "source", license: "MIT", size: 100, done: 100, state: "ready", needed: true, error: null };
const DOWNLOADS: DlState = { busy: false, paused: false, done: 200, total: 200, ram_mb: 8000, too_small: [], needs: {}, packs: [{ ...PACK, id: "engine" }, PACK] };
const NOT_TESTED_PATTERN = /not tested/;
const OFF_PATTERN = /AI is off/;
const FAILED_PATTERN = /Test failed/;
const ANSWERED_PATTERN = /Answered a test/;
const DOWNLOADING_PATTERN = /incomplete/;
const CHECKING_PATTERN = /Checking and installing/;

function checkFor(config: AiCfg): ModelCheck {
  return { requestId: "test-1", fingerprint: modelFingerprint(config, "writing"), state: "testing", at: 1000 };
}

test("provider summaries identify the saved model without exposing URL credentials or query strings", (): void => {
  const cloud: Choice = { kind: "cloud", provider: "openai", url: "https://user:secret@example.com/v1?token=private", model: "model-one" };
  assert.equal(providerLabel(cloud, "writing"), "model-one · cloud API · example.com · outside this PC");
  assert.equal(providerLabel({ kind: "file", path: "C:\\models\\my-model.gguf" }, "writing"), "my-model.gguf · file on this PC");
  assert.equal(providerLabel({ kind: "local", url: "not a URL", model: "local-model" }, "writing"), "local-model · model server · invalid address");
});

test("downloaded is distinct from runtime-tested readiness", (): void => {
  assert.match(readinessLabel({ config: CONFIG, role: "writing", downloads: DOWNLOADS }), NOT_TESTED_PATTERN);
  assert.equal(downloadLabel(PACK), "Downloaded · required by enabled helpers");
  assert.equal(downloadLabel({ ...PACK, needed: false }), "Downloaded");
});

test("AI off wins over an old successful test", (): void => {
  const config = { ...CONFIG, on: false };
  const check: ModelCheck = { ...checkFor(config), state: "passed" };
  assert.match(readinessLabel({ config, role: "writing", downloads: DOWNLOADS, check }), OFF_PATTERN);
});

test("cloud configuration is not readiness and missing keys are actionable", (): void => {
  const config: AiCfg = { ...CONFIG, models: { ...CONFIG.models, writing: { kind: "cloud", provider: "openai", model: "test-model", url: "https://example.com/v1" } } };
  assert.equal(readinessLabel({ config, role: "writing", downloads: DOWNLOADS }), "API key required.");
  assert.match(readinessLabel({ config: { ...config, keys: { ...config.keys, writing: true } }, role: "writing", downloads: DOWNLOADS }), NOT_TESTED_PATTERN);
});

test("incomplete and cancelled downloads never claim readiness", (): void => {
  const downloads = { ...DOWNLOADS, packs: DOWNLOADS.packs.map((pack: PackSt): PackSt => ({ ...pack, state: "waiting" })) };
  assert.match(readinessLabel({ config: CONFIG, role: "writing", downloads }), DOWNLOADING_PATTERN);
  assert.equal(readinessLabel({ config: CONFIG, role: "writing", downloads: { ...downloads, paused: true } }), "Downloads cancelled. Resume below before testing.");
});

test("tests report a real answer or an actionable failure", (): void => {
  const check = checkFor(CONFIG);
  const success = acceptModelTest({ config: CONFIG, check, reply: { role: "writing", requestId: check.requestId, ok: true, ms: 1400 }, now: 2000 });
  assert.equal(success?.state, "passed");
  assert.match(readinessLabel({ config: CONFIG, role: "writing", downloads: DOWNLOADS, check: success ?? undefined }), ANSWERED_PATTERN);
  const failure = acceptModelTest({ config: CONFIG, check, reply: { role: "writing", requestId: check.requestId, ok: false, error: "Server unavailable" }, now: 2000 });
  assert.match(readinessLabel({ config: CONFIG, role: "writing", downloads: DOWNLOADS, check: failure ?? undefined }), FAILED_PATTERN);
});

test("late test replies cannot verify a changed provider or superseded request", (): void => {
  const check = checkFor(CONFIG);
  const reply = { role: "writing" as const, requestId: check.requestId, ok: true };
  const changed: AiCfg = { ...CONFIG, models: { ...CONFIG.models, writing: { kind: "file", path: "other.gguf" } } };
  assert.equal(acceptModelTest({ config: changed, check, reply, now: 2000 }), null);
  assert.equal(acceptModelTest({ config: CONFIG, check: { ...check, requestId: "new-test" }, reply, now: 2000 }), null);
  assert.equal(acceptModelTest({ config: { ...CONFIG, on: false }, check, reply, now: 2000 }), null);
  assert.equal(acceptModelTest({ config: CONFIG, reply, now: 2000 }), null);
});

test("progress is bounded and finishing the download is not yet installation", (): void => {
  assert.equal(downloadPercent({ done: -5, size: 100 }), 0);
  assert.equal(downloadPercent({ done: 200, size: 100 }), 100);
  assert.equal(downloadPercent({ done: 5, size: 0 }), 0);
  assert.equal(downloadPercent({ done: Number.NaN, size: 100 }), 0);
  assert.match(downloadLabel({ ...PACK, state: "downloading" }), CHECKING_PATTERN);
});

test("server destinations distinguish loopback, private networks and external services", (): void => {
  for (const address of ["http://localhost:1234/v1", "http://127.0.0.2/v1", "http://[::1]:1234/v1"]) assert.equal(endpointLocation(address), "thisPc");
  for (const address of ["http://192.168.1.5/v1", "http://10.1.2.3/v1", "http://172.16.2.3/v1", "http://[fd00::1]/v1"]) assert.equal(endpointLocation(address), "network");
  for (const address of ["https://models.example.com/v1", "https://localhost.example.com/v1", "http://172.32.1.1/v1"]) assert.equal(endpointLocation(address), "external");
  assert.equal(endpointLocation("file:///tmp/model"), "invalid");
  assert.equal(endpointLocation("not an address"), "invalid");
});

test("a server choice outside this PC has the same data disclosure as an API choice", (): void => {
  const choice: Choice = { kind: "local", model: "test", url: "https://user:secret@models.example.com/v1?key=private" };
  const notice = providerDisclosure(choice, "brain");
  const outsidePattern = /outside this PC/;
  const contentPattern = /file contents, pictures and phone messages/;
  const secretPattern = /secret|private|user:/;
  assert.match(notice, outsidePattern);
  assert.match(notice, contentPattern);
  assert.doesNotMatch(notice, secretPattern);
  assert.match(providerLabel(choice, "brain"), outsidePattern);
});

test("a text answer cannot hide failed image or structured-output tests", (): void => {
  const check = checkFor(CONFIG);
  const result = acceptModelTest({ config: CONFIG, check, reply: { role: "writing", requestId: check.requestId, ok: true, capabilities: { text: true, images: false, structured: true } }, now: 2000 });
  const imageFailurePattern = /Images: failed/;
  const structuredSuccessPattern = /Structured output: passed/;
  assert.equal(result?.state, "partial");
  const label = readinessLabel({ config: CONFIG, role: "writing", downloads: DOWNLOADS, check: result ?? undefined });
  assert.match(label, imageFailurePattern);
  assert.match(label, structuredSuccessPattern);
  assert.equal(acceptModelTest({ config: CONFIG, check, reply: { role: "writing", requestId: check.requestId, ok: true, sees: false }, now: 2000 })?.state, "partial");
});
