// A fun fact for the start-of-day brief: one of Wikipedia's "Did you know" hooks (CC BY 3.0),
// picked by scripts/funfacts.py into funfacts.json. Offline: the list ships with the app.
// Each install walks the list in its own shuffled order, so no fact comes back until all have been
// shown; the fact holds for the whole day. The list loads only when the brief needs it.

export interface FunFact { text: string; url: string }

/** [fact without "that" or "?", Wikipedia article], best first */
type Raw = [string, string][];

let list: Promise<Raw> | null = null;
const load = () => (list ??= import("./funfacts.json").then((m) => m.default as Raw).catch(() => (list = null, [])));

const gcd = (a: number, b: number): number => (b ? gcd(b, a % b) : a);

/**
 * The n-th fact in this install's order: a shuffle of 0..len-1 set by `seed`, as a step coprime with
 * `len`, so it needs no stored order and still visits every fact once per lap. (Pure, for tests.)
 */
export function factIndex(n: number, len: number, seed: number): number {
  if (len <= 1) return 0;
  const s = Math.abs(Math.floor(seed)) || 1;
  let step = (s % (len - 1)) + 1;
  while (gcd(step, len) !== 1) step = (step % (len - 1)) + 1;
  // (seeds are epoch ms, past 32 bits: plain arithmetic, no bit shifts)
  return ((Math.floor(s / 128) % len) + (n % len) * step) % len;
}

/** "Henry Liebman hates…" → "Did you know that Henry Liebman hates…?" */
export function factLine(text: string) { return `Did you know that ${text}?`; }

export function wikiUrl(article: string) { return `https://en.wikipedia.org/wiki/${encodeURIComponent(article.replace(/ /g, "_"))}`; }

/** Fact number `n` for this install (seed: when you first met), or null if the list won't load. */
export async function funFact(n: number, seed: number): Promise<FunFact | null> {
  const all = await load();
  if (!all.length) return null;
  const [text, article] = all[factIndex(n, all.length, seed)];
  return { text: factLine(text), url: wikiUrl(article) };
}
