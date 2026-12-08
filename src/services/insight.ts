// Smart clipboard, the words: src-tauri/src/insight.rs recognises what you copied (a JWT's times, a
// timestamp, a colour, JSON, URL-encoded text) and this says something useful about it, with buttons.
// No imports, so tests can run it (tests/insight.test.ts). main.ts shows it.

export type Insight =
  | { kind: "jwt"; alg: string; iat: number | null; exp: number | null; nbf: number | null }
  | { kind: "time"; ms: number; from: "seconds" | "milliseconds" | "iso" }
  | { kind: "color"; r: number; g: number; b: number; a: number; from: "hex" | "rgb" }
  | { kind: "json"; pretty: boolean; array: boolean; items: number; bytes: number }
  | { kind: "urlEncoded"; preview: string; escapes: number };

/** A button: copy this text, or change what's on the clipboard (insight.rs `transform`). */
export type InsightAct = { label: string; copy: string } | { label: string; op: "pretty" | "minify" | "decode" };

export interface InsightView {
  /** mutes per kind (two click-aways), e.g. "clip-jwt" */
  key: string;
  icon: string;
  title: string;
  note: string;
  /** a colour to show as a swatch */
  swatch?: string;
  acts: InsightAct[];
}

/** "in 23 min", "2 h ago", "3 days ago", "just now" */
export function rel(ms: number, now: number) {
  const d = ms - now, a = Math.abs(d), m = Math.round(a / 60_000);
  const s = m < 1 ? "" : m < 60 ? `${m} min` : m < 48 * 60 ? `${Math.round(m / 6) / 10} h`.replace(".0 h", " h") : `${Math.round(m / 1440)} days`;
  if (!s) return "just now";
  return d > 0 ? `in ${s}` : `${s} ago`;
}

const hex2 = (n: number) => n.toString(16).padStart(2, "0");

export function hexOf(r: number, g: number, b: number, a = 1) {
  return `#${hex2(r)}${hex2(g)}${hex2(b)}${a < 1 ? hex2(Math.round(a * 255)) : ""}`.toUpperCase();
}

export function hslOf(r: number, g: number, b: number) {
  const [R, G, B] = [r / 255, g / 255, b / 255];
  const max = Math.max(R, G, B), min = Math.min(R, G, B), l = (max + min) / 2, d = max - min;
  let h = 0, s = 0;
  if (d) {
    s = d / (1 - Math.abs(2 * l - 1));
    h = max === R ? ((G - B) / d) % 6 : max === G ? (B - R) / d + 2 : (R - G) / d + 4;
    h = (h * 60 + 360) % 360;
  }
  return `hsl(${Math.round(h)} ${Math.round(s * 100)}% ${Math.round(l * 100)}%)`;
}

const size = (n: number) => (n < 1024 ? `${n} bytes` : n < 1024 * 1024 ? `${Math.round(n / 102.4) / 10} KB` : `${Math.round(n / 104857.6) / 10} MB`);

/**
 * What to say about a copy. `when` formats a moment as your local date and time (the app passes the
 * locale's; tests a fixed one). Null: nothing worth saying.
 */
export function describe(i: Insight, now: number, when: (ms: number) => string): InsightView | null {
  switch (i.kind) {
    case "jwt": {
      const unsigned = i.alg.toLowerCase() === "none";
      const parts = [unsigned ? "unsigned (alg: none)" : i.alg];
      if (i.iat) parts.push(`issued ${rel(i.iat * 1000, now)}`);
      if (i.nbf && i.nbf * 1000 > now) parts.push(`valid ${rel(i.nbf * 1000, now)}`);
      const title = !i.exp ? "This token never expires" : i.exp * 1000 > now ? `Token expires ${rel(i.exp * 1000, now)}` : `Token expired ${rel(i.exp * 1000, now)}`;
      return { key: "clip-jwt", icon: i.exp && i.exp * 1000 <= now ? "alert" : "clock", title, note: parts.join(" · "), acts: [] };
    }
    case "time": {
      const from = { seconds: "Unix seconds", milliseconds: "Unix ms", iso: "UTC time" }[i.from];
      const acts: InsightAct[] = [{ label: "Copy local", copy: when(i.ms) }];
      if (i.from === "iso") acts.push({ label: "Copy Unix", copy: String(Math.floor(i.ms / 1000)) });
      else acts.push({ label: "Copy ISO", copy: new Date(i.ms).toISOString() });
      return { key: "clip-time", icon: "clock", title: when(i.ms), note: `${rel(i.ms, now)} · from ${from}`, acts };
    }
    case "color": {
      const hex = hexOf(i.r, i.g, i.b, i.a);
      const rgb = i.a < 1 ? `rgb(${i.r} ${i.g} ${i.b} / ${Math.round(i.a * 100)}%)` : `rgb(${i.r} ${i.g} ${i.b})`;
      const hsl = hslOf(i.r, i.g, i.b);
      const acts: InsightAct[] = i.from === "hex" ? [{ label: "Copy RGB", copy: rgb }] : [{ label: "Copy HEX", copy: hex }];
      acts.push({ label: "Copy HSL", copy: hsl });
      return { key: "clip-color", icon: "palette", title: i.from === "hex" ? rgb : hex, note: hsl, swatch: `rgba(${i.r},${i.g},${i.b},${i.a})`, acts };
    }
    case "json": {
      const what = `${i.array ? `array of ${i.items}` : `object with ${i.items} key${i.items === 1 ? "" : "s"}`} · ${size(i.bytes)}`;
      return i.pretty
        ? { key: "clip-json", icon: "terminal", title: "JSON", note: what, acts: [{ label: "Minify", op: "minify" }] }
        : { key: "clip-json", icon: "terminal", title: "Minified JSON", note: what, acts: [{ label: "Prettify", op: "pretty" }] };
    }
    case "urlEncoded":
      return { key: "clip-url", icon: "link", title: "URL-encoded text", note: i.preview, acts: [{ label: "Copy decoded", op: "decode" }] };
  }
  return null;
}
