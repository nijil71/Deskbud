import { test } from "node:test";
import assert from "node:assert/strict";
import { installPreparedUpdate, ReleaseChecker } from "../src/services/releasecheck.ts";
import { UPDATE_CHECK_INTERVAL_MS, UPDATE_CHECK_RETRY_MS } from "../src/services/update.constants.ts";

const HTTP_FAILURE_PATTERN = /HTTP 503/;

test("release checks report HTTP errors, retry sooner, and recover", async (): Promise<void> => {
  let currentTime = 0;
  let requests = 0;
  const checker = new ReleaseChecker({
    getCurrentVersion: async (): Promise<string> => "2.1.0",
    now: (): number => currentTime,
    fetchRelease: async (_input: string | URL | Request, options?: RequestInit): Promise<Response> => {
      requests += 1;
      assert.ok(options?.signal instanceof AbortSignal);
      return requests === 1 ? new Response(null, { status: 503 }) : Response.json({ tag_name: "v2.2.0" });
    },
  });
  assert.match((await checker.check(false)).error ?? "", HTTP_FAILURE_PATTERN);
  await checker.check(false);
  assert.equal(requests, 1);
  currentTime = UPDATE_CHECK_RETRY_MS;
  assert.equal((await checker.check(false)).update?.version, "2.2.0");
  assert.equal(requests, 2);
  currentTime += UPDATE_CHECK_INTERVAL_MS - 1;
  await checker.check(false);
  assert.equal(requests, 2);
});

test("failed manual checks preserve a known update and expose the failure", async (): Promise<void> => {
  let requests = 0;
  const checker = new ReleaseChecker({
    getCurrentVersion: async (): Promise<string> => "2.1.0",
    fetchRelease: async (): Promise<Response> => {
      requests += 1;
      if (requests > 1) throw new TypeError("offline");
      return Response.json({ tag_name: "v2.2.0", html_url: "https://untrusted.example/" });
    },
  });
  const first = await checker.check(true);
  assert.equal(first.update?.url, "https://github.com/nijil71/Deskbud/releases/tag/v2.2.0");
  const failed = await checker.check(true);
  assert.equal(failed.error, "offline");
  assert.deepEqual(failed.update, first.update);
});

test("up-to-date and missing releases are successful checks", async (): Promise<void> => {
  for (const response of [Response.json({ tag_name: "v2.1.0" }), new Response(null, { status: 404 })]) {
    const checker = new ReleaseChecker({
      getCurrentVersion: async (): Promise<string> => "2.1.0",
      fetchRelease: async (): Promise<Response> => response,
    });
    assert.deepEqual(await checker.check(true), { update: null, error: null });
  }
});

test("malformed JSON and release versions never mean up-to-date", async (): Promise<void> => {
  for (const response of [new Response("not JSON"), Response.json({}), Response.json({ tag_name: "not-a-version" })]) {
    const checker = new ReleaseChecker({
      getCurrentVersion: async (): Promise<string> => "2.1.0",
      fetchRelease: async (): Promise<Response> => response,
    });
    assert.ok((await checker.check(true)).error);
  }
});

test("disabling auto-install after download keeps the installer pending", async (): Promise<void> => {
  let installations = 0;
  let flushes = 0;
  const installed = await installPreparedUpdate({
    manual: false,
    readPreferences: async (): Promise<{ auto: boolean }> => ({ auto: false }),
    flushBeforeQuit: async (): Promise<void> => { flushes += 1; },
    install: async (): Promise<void> => { installations += 1; },
  });
  assert.equal(installed, false);
  assert.equal(flushes, 0);
  assert.equal(installations, 0);
});

test("disabling auto-install while saving the session prevents installation", async (): Promise<void> => {
  let automatic = true;
  let installations = 0;
  const installed = await installPreparedUpdate({
    manual: false,
    readPreferences: async (): Promise<{ auto: boolean }> => ({ auto: automatic }),
    flushBeforeQuit: async (): Promise<void> => { automatic = false; },
    install: async (): Promise<void> => { installations += 1; },
  });
  assert.equal(installed, false);
  assert.equal(installations, 0);
});

test("enabled automatic updates and explicit manual installs still run", async (): Promise<void> => {
  for (const manual of [false, true]) {
    const steps: string[] = [];
    assert.equal(await installPreparedUpdate({
      manual,
      readPreferences: async (): Promise<{ auto: boolean }> => ({ auto: !manual }),
      flushBeforeQuit: async (): Promise<void> => { steps.push("flush"); },
      install: async (): Promise<void> => { steps.push("install"); },
    }), true);
    assert.deepEqual(steps, ["flush", "install"]);
  }
});
