// GitHub alerts, the pure part: read one look at GitHub (src-tauri/src/gh.rs asks for it through
// the GitHub CLI) and work out what changed since the last look. No imports, so tests can run it.
// Tested in tests/github.test.ts; services/ghwatch.ts polls and brain/main do the talking.

export type Ci = "pass" | "fail" | "pending" | "";

export interface Pr {
  key: string;        // "owner/repo#12"
  repo: string;
  number: number;
  title: string;
  url: string;
  state: "OPEN" | "MERGED" | "CLOSED";
  draft: boolean;
  /** APPROVED · CHANGES_REQUESTED · REVIEW_REQUIRED · "" */
  review: string;
  ci: Ci;
  sha: string;
  mergedBy: string;
  approvedBy: string[];
  changesBy: string[];
}

export interface ReviewAsk { key: string; repo: string; number: number; title: string; url: string; author: string; draft: boolean }

/** The newest commit on a repo's default branch. */
export interface Branch { repo: string; branch: string; sha: string; headline: string; url: string; author: string; ci: Ci }

export interface GhSnap { login: string; mine: Pr[]; reviews: ReviewAsk[]; branches: Branch[] }

export type GhKind = "approved" | "changes" | "merged" | "ci-failed" | "ci-fixed" | "review" | "main-failed" | "main-fixed";

export interface GhAlert { kind: GhKind; key: string; repo: string; title: string; url: string; number?: number; who?: string; branch?: string }

/** A commit's combined checks, in three words. */
export function ciOf(state: unknown): Ci {
  switch (state) {
    case "SUCCESS": return "pass";
    case "FAILURE": case "ERROR": return "fail";
    case "PENDING": case "EXPECTED": return "pending";
    default: return "";
  }
}

const str = (v: unknown) => (typeof v === "string" ? v : "");

/** The GraphQL response's `data`, as plain lists. Null when it isn't a GitHub answer at all. */
export function parseSnap(data: any): GhSnap | null {
  const login = str(data?.viewer?.login);
  if (!login) return null;
  const nodes = (x: any): any[] => (Array.isArray(x?.nodes) ? x.nodes.filter(Boolean) : []);
  const mine: Pr[] = nodes(data.viewer.pullRequests).map((p) => {
    const repo = str(p.repository?.nameWithOwner);
    const commit = nodes(p.commits)[0]?.commit;
    const by = (state: string) => nodes(p.latestReviews).filter((r) => r.state === state).map((r) => str(r.author?.login)).filter(Boolean);
    return {
      key: `${repo}#${p.number}`, repo, number: Number(p.number) || 0, title: str(p.title), url: str(p.url),
      state: p.state === "MERGED" || p.state === "CLOSED" ? p.state : "OPEN", draft: !!p.isDraft,
      review: str(p.reviewDecision), ci: ciOf(commit?.statusCheckRollup?.state), sha: str(commit?.oid),
      mergedBy: str(p.mergedBy?.login), approvedBy: by("APPROVED"), changesBy: by("CHANGES_REQUESTED"),
    };
  }).filter((p) => p.repo && p.number);
  const reviews: ReviewAsk[] = nodes(data.reviews).filter((p) => p.number && p.repository).map((p) => {
    const repo = str(p.repository.nameWithOwner);
    return { key: `${repo}#${p.number}`, repo, number: Number(p.number), title: str(p.title), url: str(p.url), author: str(p.author?.login), draft: !!p.isDraft };
  });
  const branches: Branch[] = Object.keys(data).filter((k) => /^r\d+$/.test(k)).map((k) => data[k]).filter((r) => r?.defaultBranchRef?.target?.oid).map((r) => {
    const t = r.defaultBranchRef.target;
    return { repo: str(r.nameWithOwner), branch: str(r.defaultBranchRef.name), sha: str(t.oid), headline: str(t.messageHeadline), url: str(t.url), author: str(t.author?.user?.login), ci: ciOf(t.statusCheckRollup?.state) };
  });
  return { login, mine, reviews, branches };
}

/**
 * What changed between two looks. The first look (prev null) only sets the starting point, so a
 * restart doesn't repeat old news. Pull requests that weren't in the last look (new, or just back in
 * the list) also start quietly. Only your own commits count on a repo's main branch.
 */
export function ghDiff(prev: GhSnap | null, next: GhSnap): GhAlert[] {
  if (!prev) return [];
  const out: GhAlert[] = [];
  const me = next.login;
  const before = new Map(prev.mine.map((p) => [p.key, p]));
  for (const p of next.mine) {
    const q = before.get(p.key);
    if (!q) continue;
    const base = { key: p.key, repo: p.repo, title: p.title, url: p.url, number: p.number };
    if (p.state === "MERGED" && q.state === "OPEN") {
      if (p.mergedBy && p.mergedBy !== me) out.push({ ...base, kind: "merged", who: p.mergedBy });
      continue;
    }
    if (p.state !== "OPEN") continue;
    if (p.review !== q.review && p.review === "APPROVED") out.push({ ...base, kind: "approved", who: p.approvedBy.join(", ") });
    if (p.review !== q.review && p.review === "CHANGES_REQUESTED") out.push({ ...base, kind: "changes", who: p.changesBy.join(", ") });
    if (p.ci === "fail" && (q.ci !== "fail" || q.sha !== p.sha)) out.push({ ...base, kind: "ci-failed" });
    if (p.ci === "pass" && q.ci === "fail") out.push({ ...base, kind: "ci-fixed" });
  }
  const asked = new Set(prev.reviews.map((r) => r.key));
  for (const r of next.reviews) {
    if (!asked.has(r.key) && !r.draft) out.push({ kind: "review", key: r.key, repo: r.repo, title: r.title, url: r.url, number: r.number, who: r.author });
  }
  const last = new Map(prev.branches.map((b) => [b.repo, b]));
  for (const b of next.branches) {
    const q = last.get(b.repo);
    if (!q || b.author !== me) continue;
    const base = { key: `${b.repo}@${b.branch}`, repo: b.repo, title: b.headline, url: b.url, branch: b.branch };
    if (b.ci === "fail" && (q.ci !== "fail" || q.sha !== b.sha)) out.push({ ...base, kind: "main-failed" });
    if (b.ci === "pass" && q.ci === "fail") out.push({ ...base, kind: "main-fixed" });
  }
  return out;
}

const esc = (t: string) => t.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
const short = (t: string, n = 60) => (t.length > n ? t.slice(0, n - 1) + "…" : t);
const repoName = (r: string) => r.split("/")[1] ?? r;

/** What he says (HTML), what he holds up, and whether it's good news. */
export function alertText(a: GhAlert): { html: string; sign: string; good: boolean } {
  const pr = `<b>#${a.number} ${esc(short(a.title))}</b><br><small>${esc(repoName(a.repo))}</small>`;
  const who = a.who ? esc(a.who) : "";
  switch (a.kind) {
    case "approved": return { html: `✅ ${who || "Someone"} approved ${pr}`, sign: "Approved!", good: true };
    case "changes": return { html: `✏️ ${who || "A reviewer"} asked for changes on ${pr}`, sign: "Changes", good: false };
    case "merged": return { html: `🎉 ${who} merged ${pr}`, sign: "Merged!", good: true };
    case "ci-failed": return { html: `❌ Checks failed on ${pr}`, sign: "CI ✗", good: false };
    case "ci-fixed": return { html: `✅ Checks pass again on ${pr}`, sign: "CI ✓", good: true };
    case "review": return { html: `👀 ${who || "Someone"} asked you to review ${pr}`, sign: "Review?", good: false };
    case "main-failed": return { html: `❌ Checks failed on <b>${esc(a.branch ?? "main")}</b> in <b>${esc(repoName(a.repo))}</b><br><small>${esc(short(a.title))}</small>`, sign: "CI ✗", good: false };
    case "main-fixed": return { html: `✅ <b>${esc(a.branch ?? "main")}</b> in <b>${esc(repoName(a.repo))}</b> is green again`, sign: "CI ✓", good: true };
  }
}

export interface GhTodo { icon: string; text: string; note: string; url: string }

/** What's waiting for you right now (the right-click menu's "GitHub · n"), most urgent first. */
export function ghTodo(s: GhSnap | null): GhTodo[] {
  if (!s) return [];
  const out: GhTodo[] = [];
  for (const b of s.branches) if (b.ci === "fail" && b.author === s.login) out.push({ icon: "alert", text: `${repoName(b.repo)} · ${b.branch}`, note: "checks failing", url: b.url });
  for (const p of s.mine) {
    if (p.state !== "OPEN") continue;
    const t = `#${p.number} ${p.title}`;
    if (p.ci === "fail") out.push({ icon: "alert", text: t, note: `${repoName(p.repo)} · checks failing`, url: p.url });
    else if (p.review === "CHANGES_REQUESTED") out.push({ icon: "pencil", text: t, note: `${repoName(p.repo)} · changes requested`, url: p.url });
    else if (p.review === "APPROVED" && p.ci !== "pending" && !p.draft) out.push({ icon: "check", text: t, note: `${repoName(p.repo)} · approved, ready to merge`, url: p.url });
  }
  for (const r of s.reviews) if (!r.draft) out.push({ icon: "eye", text: `#${r.number} ${r.title}`, note: `${repoName(r.repo)} · review for ${r.author || "someone"}`, url: r.url });
  return out;
}
