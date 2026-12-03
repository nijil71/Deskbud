import { test } from "node:test";
import assert from "node:assert/strict";
import { parseSnap, ghDiff, ghTodo, alertText, ciOf, type GhSnap } from "../src/services/github.ts";
import { hiddenShortcuts, abbrProblem } from "../src/services/snippets.ts";

// the shape gh.rs's GraphQL request returns (trimmed to what we read)
function data(o: { review?: string; ci?: string; sha?: string; state?: string; mergedBy?: string; reviews?: any[]; main?: string; mainSha?: string; mainAuthor?: string } = {}) {
  return {
    viewer: {
      login: "me",
      pullRequests: { nodes: [{
        number: 12, title: "Add <shelf> drag", url: "https://github.com/me/app/pull/12", state: o.state ?? "OPEN", isDraft: false,
        reviewDecision: o.review ?? "REVIEW_REQUIRED", repository: { nameWithOwner: "me/app" }, mergedBy: o.mergedBy ? { login: o.mergedBy } : null,
        latestReviews: { nodes: [{ state: "APPROVED", author: { login: "ana" } }, { state: "COMMENTED", author: { login: "bo" } }] },
        commits: { nodes: [{ commit: { oid: o.sha ?? "a1", statusCheckRollup: o.ci ? { state: o.ci } : null } }] },
      }] },
    },
    reviews: { nodes: o.reviews ?? [] },
    r0: { nameWithOwner: "me/app", defaultBranchRef: { name: "main", target: { oid: o.mainSha ?? "m1", messageHeadline: "fix: thing", url: "https://github.com/me/app/commit/m1", author: { user: { login: o.mainAuthor ?? "me" } }, statusCheckRollup: o.main ? { state: o.main } : null } } },
    r1: null, // a repo you can't see
  };
}
const snap = (o: Parameters<typeof data>[0] = {}) => parseSnap(data(o))!;
const kinds = (p: GhSnap, n: GhSnap) => ghDiff(p, n).map((a) => a.kind);

test("github: reads the GraphQL answer into plain lists", () => {
  const s = snap({ ci: "FAILURE", review: "APPROVED", reviews: [{ number: 7, title: "Bump", url: "u", isDraft: false, author: { login: "kim" }, repository: { nameWithOwner: "org/lib" } }, {}] });
  assert.equal(s.login, "me");
  assert.deepEqual(s.mine[0], { key: "me/app#12", repo: "me/app", number: 12, title: "Add <shelf> drag", url: "https://github.com/me/app/pull/12", state: "OPEN", draft: false, review: "APPROVED", ci: "fail", sha: "a1", mergedBy: "", approvedBy: ["ana"], changesBy: [] });
  assert.deepEqual(s.reviews.map((r) => r.key), ["org/lib#7"], "the empty node (an issue, not a PR) is skipped");
  assert.deepEqual(s.branches, [{ repo: "me/app", branch: "main", sha: "m1", headline: "fix: thing", url: "https://github.com/me/app/commit/m1", author: "me", ci: "" }]);
  assert.equal(parseSnap(null), null);
  assert.equal(parseSnap({ viewer: {} }), null);
  assert.deepEqual([ciOf("SUCCESS"), ciOf("ERROR"), ciOf("EXPECTED"), ciOf(null)], ["pass", "fail", "pending", ""]);
});

test("github: the first look is only a starting point", () => {
  assert.deepEqual(ghDiff(null, snap({ ci: "FAILURE", review: "APPROVED" })), []);
});

test("github: approval, changes requested and merges by someone else", () => {
  assert.deepEqual(kinds(snap(), snap({ review: "APPROVED" })), ["approved"]);
  assert.equal(ghDiff(snap(), snap({ review: "APPROVED" }))[0].who, "ana");
  assert.deepEqual(kinds(snap(), snap({ review: "CHANGES_REQUESTED" })), ["changes"]);
  assert.deepEqual(kinds(snap({ review: "APPROVED" }), snap({ review: "APPROVED" })), [], "said once");
  assert.deepEqual(kinds(snap(), snap({ state: "MERGED", mergedBy: "ana" })), ["merged"]);
  assert.deepEqual(kinds(snap(), snap({ state: "MERGED", mergedBy: "me" })), [], "you merged it yourself");
});

test("github: checks failing, failing again after a new push, and fixed", () => {
  assert.deepEqual(kinds(snap({ ci: "PENDING" }), snap({ ci: "FAILURE" })), ["ci-failed"]);
  assert.deepEqual(kinds(snap({ ci: "FAILURE" }), snap({ ci: "FAILURE" })), [], "still the same failure");
  assert.deepEqual(kinds(snap({ ci: "FAILURE" }), snap({ ci: "FAILURE", sha: "a2" })), ["ci-failed"], "a new push failed too");
  assert.deepEqual(kinds(snap({ ci: "FAILURE" }), snap({ ci: "PENDING", sha: "a2" })), []);
  assert.deepEqual(kinds(snap({ ci: "FAILURE" }), snap({ ci: "SUCCESS", sha: "a2" })), ["ci-fixed"]);
  assert.deepEqual(kinds(snap({ ci: "PENDING" }), snap({ ci: "SUCCESS" })), [], "passing is the normal case");
});

test("github: new review requests (not drafts), once", () => {
  const ask = (n: number, draft = false) => ({ number: n, title: `PR ${n}`, url: "u", isDraft: draft, author: { login: "kim" }, repository: { nameWithOwner: "org/lib" } });
  const a = ghDiff(snap({ reviews: [ask(1)] }), snap({ reviews: [ask(1), ask(2), ask(3, true)] }));
  assert.deepEqual(a.map((x) => [x.kind, x.number, x.who]), [["review", 2, "kim"]]);
});

test("github: main branch checks, only for your own commits", () => {
  assert.deepEqual(kinds(snap({ main: "PENDING" }), snap({ main: "FAILURE" })), ["main-failed"]);
  assert.deepEqual(kinds(snap({ main: "PENDING" }), snap({ main: "FAILURE", mainAuthor: "bo" })), [], "someone else's commit");
  assert.deepEqual(kinds(snap({ main: "FAILURE" }), snap({ main: "SUCCESS", mainSha: "m2" })), ["main-fixed"]);
});

test("github: what's waiting for you, and safe bubble text", () => {
  const s = snap({ ci: "FAILURE", main: "FAILURE", reviews: [{ number: 7, title: "Bump", url: "u7", isDraft: false, author: { login: "kim" }, repository: { nameWithOwner: "org/lib" } }] });
  assert.deepEqual(ghTodo(s).map((t) => t.note), ["checks failing", "app · checks failing", "lib · review for kim"]);
  assert.deepEqual(ghTodo(snap({ review: "APPROVED", ci: "SUCCESS" })).map((t) => t.note), ["app · approved, ready to merge"]);
  assert.deepEqual(ghTodo(null), []);
  const t = alertText(ghDiff(snap({ ci: "PENDING" }), snap({ ci: "FAILURE" }))[0]);
  assert.ok(t.html.includes("&lt;shelf&gt;") && !t.html.includes("<shelf>"), t.html);
  assert.equal(t.sign, "CI ✗");
});

test("text shortcuts: rules and shortcuts that can never be typed", () => {
  assert.equal(abbrProblem(";addr"), "");
  assert.equal(abbrProblem("a"), "At least 2 characters");
  assert.equal(abbrProblem("my sig"), "No spaces");
  assert.deepEqual(hiddenShortcuts([{ abbr: ";ad", text: "" }, { abbr: ";addr", text: "" }, { abbr: ";date", text: "" }]), [{ abbr: ";addr", by: ";ad" }]);
  assert.deepEqual(hiddenShortcuts([{ abbr: "xaddr", text: "" }, { abbr: ";addr", text: "" }]), [], "same ending is fine");
  assert.deepEqual(hiddenShortcuts([{ abbr: ";sig2", text: "" }, { abbr: "g2", text: "" }]), [], "fires only when complete: ;sig2 ends with g2 but completes at the same key");
});
