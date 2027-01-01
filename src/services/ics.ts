// A small iCalendar (.ics) reader: just enough to know which meetings happen in a window of time.
// Handles what Outlook, Google Calendar and iCloud publish: time zones (IANA names, Windows names
// with their VTIMEZONE rules, UTC, floating), all-day events, recurring events (DAILY / WEEKLY /
// MONTHLY / YEARLY with INTERVAL, COUNT, UNTIL, BYDAY incl. "2TU" / "-1FR", BYMONTHDAY, BYMONTH,
// BYSETPOS), EXDATE / RDATE, moved or cancelled single occurrences (RECURRENCE-ID), free time.
// Pure functions (no DOM, no Tauri), so tests/ics.test.ts can run them in Node.

export interface CalEvent {
  /** stable per occurrence: UID + original start */
  id: string;
  title: string;
  start: number; // epoch ms
  end: number;
  allDay: boolean;
  location: string;
  /** a link to join the call (Teams, Zoom, Meet, Webex), if one was found */
  url: string;
  /** shown as busy (not "free") */
  busy: boolean;
}

interface Prop { name: string; params: Record<string, string>; value: string }
type Comp = { type: string; props: Prop[]; kids: Comp[] };

/** "wall time": the clock-face time in the event's zone, as if it were UTC (easy day arithmetic). */
type Wall = number;
const DAY = 86_400_000;

// ------------------------------------------------------------------ parsing

function unfold(text: string): string[] {
  return text.replace(/\r\n?/g, "\n").replace(/\n[ \t]/g, "").split("\n").filter((l) => l.trim());
}

function parseLine(line: string): Prop | null {
  // NAME;PARAM=a;PARAM2="b:c":value  (a colon inside quotes isn't the separator)
  let i = 0, q = false;
  for (; i < line.length; i++) {
    const c = line[i];
    if (c === '"') q = !q;
    else if (c === ":" && !q) break;
  }
  if (i >= line.length) return null;
  const head = line.slice(0, i), value = line.slice(i + 1);
  const parts = head.match(/(?:[^;"]|"[^"]*")+/g) ?? [];
  const name = (parts.shift() ?? "").toUpperCase();
  const params: Record<string, string> = {};
  for (const p of parts) {
    const eq = p.indexOf("=");
    if (eq > 0) params[p.slice(0, eq).toUpperCase()] = p.slice(eq + 1).replace(/^"|"$/g, "");
  }
  return { name, params, value };
}

function parse(text: string): Comp {
  const root: Comp = { type: "ROOT", props: [], kids: [] };
  const stack = [root];
  for (const line of unfold(text)) {
    const p = parseLine(line);
    if (!p) continue;
    const top = stack[stack.length - 1];
    if (p.name === "BEGIN") { const c: Comp = { type: p.value.trim().toUpperCase(), props: [], kids: [] }; top.kids.push(c); stack.push(c); }
    else if (p.name === "END") { if (stack.length > 1) stack.pop(); }
    else top.props.push(p);
  }
  return root;
}

const prop = (c: Comp, name: string) => c.props.find((p) => p.name === name);
const props = (c: Comp, name: string) => c.props.filter((p) => p.name === name);
const unescape = (s: string) => s.replace(/\\n/gi, "\n").replace(/\\([,;\\])/g, "$1");

// ------------------------------------------------------------------ time zones

/** Windows zone names Outlook uses, for the cases where a file has no VTIMEZONE block. */
const WINDOWS_ZONES: Record<string, string> = {
  "UTC": "UTC", "Coordinated Universal Time": "UTC", "GMT Standard Time": "Europe/London", "Greenwich Standard Time": "Atlantic/Reykjavik",
  "W. Europe Standard Time": "Europe/Berlin", "Central Europe Standard Time": "Europe/Budapest", "Romance Standard Time": "Europe/Paris",
  "Central European Standard Time": "Europe/Warsaw", "E. Europe Standard Time": "Europe/Chisinau", "FLE Standard Time": "Europe/Kiev",
  "GTB Standard Time": "Europe/Bucharest", "Russian Standard Time": "Europe/Moscow", "Turkey Standard Time": "Europe/Istanbul",
  "Israel Standard Time": "Asia/Jerusalem", "South Africa Standard Time": "Africa/Johannesburg", "Arabian Standard Time": "Asia/Dubai",
  "Arab Standard Time": "Asia/Riyadh", "Pakistan Standard Time": "Asia/Karachi", "India Standard Time": "Asia/Kolkata",
  "Sri Lanka Standard Time": "Asia/Colombo", "Nepal Standard Time": "Asia/Kathmandu", "Bangladesh Standard Time": "Asia/Dhaka",
  "SE Asia Standard Time": "Asia/Bangkok", "Singapore Standard Time": "Asia/Singapore", "China Standard Time": "Asia/Shanghai",
  "Taipei Standard Time": "Asia/Taipei", "Tokyo Standard Time": "Asia/Tokyo", "Korea Standard Time": "Asia/Seoul",
  "AUS Eastern Standard Time": "Australia/Sydney", "E. Australia Standard Time": "Australia/Brisbane", "Cen. Australia Standard Time": "Australia/Adelaide",
  "W. Australia Standard Time": "Australia/Perth", "New Zealand Standard Time": "Pacific/Auckland", "Eastern Standard Time": "America/New_York",
  "Central Standard Time": "America/Chicago", "Mountain Standard Time": "America/Denver", "US Mountain Standard Time": "America/Phoenix",
  "Pacific Standard Time": "America/Los_Angeles", "Alaskan Standard Time": "America/Anchorage", "Hawaiian Standard Time": "Pacific/Honolulu",
  "Atlantic Standard Time": "America/Halifax", "Newfoundland Standard Time": "America/St_Johns", "E. South America Standard Time": "America/Sao_Paulo",
  "Argentina Standard Time": "America/Buenos_Aires", "SA Pacific Standard Time": "America/Bogota", "Central Standard Time (Mexico)": "America/Mexico_City",
  "Egypt Standard Time": "Africa/Cairo", "W. Central Africa Standard Time": "Africa/Lagos", "E. Africa Standard Time": "Africa/Nairobi",
  "Morocco Standard Time": "Africa/Casablanca", "Iran Standard Time": "Asia/Tehran", "Afghanistan Standard Time": "Asia/Kabul",
  "Myanmar Standard Time": "Asia/Yangon", "North Asia East Standard Time": "Asia/Irkutsk", "Ekaterinburg Standard Time": "Asia/Yekaterinburg",
};

const ianaOk = new Map<string, boolean>();
function isIana(tz: string) {
  let ok = ianaOk.get(tz);
  if (ok === undefined) {
    try { new Intl.DateTimeFormat("en-US", { timeZone: tz }); ok = true; } catch { ok = false; }
    ianaOk.set(tz, ok);
  }
  return ok;
}

const fmts = new Map<string, Intl.DateTimeFormat>();
/** The zone's offset from UTC (ms) at instant `utc`. */
function ianaOffset(tz: string, utc: number): number {
  let f = fmts.get(tz);
  if (!f) {
    f = new Intl.DateTimeFormat("en-US", { timeZone: tz, hourCycle: "h23", year: "numeric", month: "numeric", day: "numeric", hour: "numeric", minute: "numeric", second: "numeric" });
    fmts.set(tz, f);
  }
  const p: Record<string, number> = {};
  for (const x of f.formatToParts(new Date(utc))) if (x.type !== "literal") p[x.type] = +x.value;
  return Date.UTC(p.year, p.month - 1, p.day, p.hour % 24, p.minute, p.second) - Math.floor(utc / 1000) * 1000;
}

/** A VTIMEZONE: its STANDARD / DAYLIGHT parts, each "from this wall time on, the offset is X". */
interface TzPart { offTo: number; offFrom: number; start: Wall; rule: Rule | null; rdates: Wall[] }

function parseOffset(s: string): number {
  const m = s.trim().match(/^([+-])(\d\d)(\d\d)(\d\d)?$/);
  if (!m) return 0;
  return (m[1] === "-" ? -1 : 1) * ((+m[2] * 60 + +m[3]) * 60 + +(m[4] ?? 0)) * 1000;
}

function vtzParts(c: Comp): TzPart[] {
  return c.kids.filter((k) => k.type === "STANDARD" || k.type === "DAYLIGHT").map((k) => ({
    offTo: parseOffset(prop(k, "TZOFFSETTO")?.value ?? "+0000"),
    offFrom: parseOffset(prop(k, "TZOFFSETFROM")?.value ?? "+0000"),
    start: parseWall(prop(k, "DTSTART")?.value ?? "19700101T000000").wall,
    rule: prop(k, "RRULE") ? parseRule(prop(k, "RRULE")!.value) : null,
    rdates: props(k, "RDATE").flatMap((p) => p.value.split(",").map((v) => parseWall(v).wall)),
  }));
}

/** Offset (ms) at a wall time, from VTIMEZONE rules: the latest transition at or before it wins. */
function vtzOffset(parts: TzPart[], wall: Wall): number {
  let best = -Infinity, off = parts[0]?.offTo ?? 0;
  const y = new Date(wall).getUTCFullYear();
  for (const p of parts) {
    const onsets = p.rule ? expandRule(p.start, p.rule, Date.UTC(y - 1, 0, 1), Date.UTC(y + 1, 0, 1), null, 400) : [p.start];
    for (const t of [...onsets, ...p.rdates]) {
      // a transition's wall time is in the offset that was in force before it
      if (t <= wall && t > best) { best = t; off = p.offTo; }
    }
  }
  return off;
}

type Zone = { kind: "utc" } | { kind: "local" } | { kind: "iana"; tz: string } | { kind: "vtz"; parts: TzPart[] };

/** wall time in a zone → epoch ms */
function toUtc(wall: Wall, z: Zone): number {
  switch (z.kind) {
    case "utc": return wall;
    case "local": {
      const d = new Date(wall);
      return new Date(d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate(), d.getUTCHours(), d.getUTCMinutes(), d.getUTCSeconds()).getTime();
    }
    case "iana": {
      // two rounds settle DST edges
      let u = wall - ianaOffset(z.tz, wall);
      u = wall - ianaOffset(z.tz, u);
      return u;
    }
    case "vtz": return wall - vtzOffset(z.parts, wall);
  }
}

// ------------------------------------------------------------------ dates and rules

/** "20261202T143000Z" / "20261202T143000" / "20261202" */
function parseWall(v: string): { wall: Wall; utc: boolean; date: boolean } {
  const m = v.trim().match(/^(\d{4})(\d\d)(\d\d)(?:T(\d\d)(\d\d)(\d\d)?(Z)?)?/);
  if (!m) return { wall: NaN, utc: false, date: true };
  return { wall: Date.UTC(+m[1], +m[2] - 1, +m[3], +(m[4] ?? 0), +(m[5] ?? 0), +(m[6] ?? 0)), utc: !!m[7], date: !m[4] };
}

interface Rule {
  freq: "DAILY" | "WEEKLY" | "MONTHLY" | "YEARLY";
  interval: number;
  count: number | null;
  until: string | null;
  byday: { n: number; wd: number }[];
  bymonthday: number[];
  bymonth: number[];
  bysetpos: number[];
  wkst: number;
}
const WD: Record<string, number> = { SU: 0, MO: 1, TU: 2, WE: 3, TH: 4, FR: 5, SA: 6 };

function parseRule(v: string): Rule | null {
  const kv: Record<string, string> = {};
  for (const part of v.split(";")) { const [k, x] = part.split("="); if (k && x !== undefined) kv[k.toUpperCase()] = x.toUpperCase(); }
  if (!["DAILY", "WEEKLY", "MONTHLY", "YEARLY"].includes(kv.FREQ)) return null;
  const nums = (s?: string) => (s ? s.split(",").map(Number).filter((n) => Number.isFinite(n) && n !== 0) : []);
  return {
    freq: kv.FREQ as Rule["freq"],
    interval: Math.max(1, +(kv.INTERVAL ?? 1) || 1),
    count: kv.COUNT ? Math.max(1, +kv.COUNT) : null,
    until: kv.UNTIL ?? null,
    byday: (kv.BYDAY ?? "").split(",").map((s) => s.match(/^([+-]?\d+)?(SU|MO|TU|WE|TH|FR|SA)$/)).filter(Boolean).map((m) => ({ n: m![1] ? +m![1] : 0, wd: WD[m![2]] })),
    bymonthday: nums(kv.BYMONTHDAY),
    bymonth: nums(kv.BYMONTH),
    bysetpos: nums(kv.BYSETPOS),
    wkst: WD[kv.WKST ?? "MO"] ?? 1,
  };
}

const dayOf = (w: Wall) => Math.floor(w / DAY) * DAY;
const tod = (w: Wall) => w - dayOf(w);
const daysInMonth = (y: number, m: number) => new Date(Date.UTC(y, m + 1, 0)).getUTCDate();

interface MonthDaysOptions {
  year: number;
  monthIndex: number;
  rule: Rule;
  startDayOfMonth: number;
}

/** Apply positions to the complete frequency interval, before COUNT and UNTIL. */
function selectPositions(candidates: number[], positions: number[]): number[] {
  const sorted = [...new Set(candidates)].sort((first: number, second: number): number => first - second);
  if (!positions.length) return sorted;
  const selected = positions
    .map((position: number): number | undefined => sorted[position > 0 ? position - 1 : sorted.length + position])
    .filter((candidate: number | undefined): candidate is number => candidate !== undefined);
  return [...new Set(selected)].sort((first: number, second: number): number => first - second);
}

/** BYMONTHDAY and BYDAY constrain the same set of days when both are present. */
function monthDays(options: MonthDaysOptions): number[] {
  const { year, monthIndex, rule, startDayOfMonth } = options;
  const monthLength = daysInMonth(year, monthIndex);
  const weekdayDays = new Set<number>();
  for (const { n: ordinal, wd: weekday } of rule.byday) {
    const matches: number[] = [];
    for (let dayOfMonth = 1; dayOfMonth <= monthLength; dayOfMonth += 1) {
      if (new Date(Date.UTC(year, monthIndex, dayOfMonth)).getUTCDay() === weekday) matches.push(dayOfMonth);
    }
    for (const selectedDay of selectPositions(matches, ordinal ? [ordinal] : [])) weekdayDays.add(selectedDay);
  }
  if (rule.bymonthday.length) {
    return [...new Set(rule.bymonthday
      .map((monthDay: number): number => monthDay > 0 ? monthDay : monthLength + monthDay + 1)
      .filter((monthDay: number): boolean => monthDay >= 1 && monthDay <= monthLength && (!rule.byday.length || weekdayDays.has(monthDay))))]
      .sort((first: number, second: number): number => first - second);
  }
  if (rule.byday.length) return [...weekdayDays].sort((first: number, second: number): number => first - second);
  return startDayOfMonth <= monthLength ? [startDayOfMonth] : [];
}

/**
 * Occurrence start times (wall) of a rule from `start`, those that fall in [from, to) only
 * (but COUNT is counted from the very first). `untilOk` decides whether one is past UNTIL.
 */
function expandRule(start: Wall, r: Rule, from: Wall, to: Wall, untilOk: ((w: Wall) => boolean) | null, cap = 5000): Wall[] {
  const out: Wall[] = [];
  const t = tod(start), d0 = new Date(start);
  const y0 = d0.getUTCFullYear(), m0 = d0.getUTCMonth(), dom0 = d0.getUTCDate();
  let emitted = 0;
  // without COUNT, skip ahead to just before the window instead of walking from the start
  let k = 0;
  if (r.count === null && from > start) {
    const span = r.freq === "DAILY" ? DAY * r.interval : r.freq === "WEEKLY" ? 7 * DAY * r.interval : 0;
    if (span) k = Math.max(0, Math.floor((from - start) / span) - 1);
    else {
      const f = new Date(from);
      const months = (f.getUTCFullYear() - y0) * 12 + f.getUTCMonth() - m0;
      k = Math.max(0, Math.floor((r.freq === "MONTHLY" ? months : months / 12) / r.interval) - 1);
    }
  }
  for (let guard = 0; guard < cap; guard++, k++) {
    let cands: Wall[] = [];
    if (r.freq === "DAILY") {
      const d = dayOf(start) + k * r.interval * DAY;
      const dt = new Date(d);
      if ((!r.byday.length || r.byday.some((b) => b.wd === dt.getUTCDay())) && (!r.bymonth.length || r.bymonth.includes(dt.getUTCMonth() + 1))
        && (!r.bymonthday.length || r.bymonthday.some((monthDay: number): boolean =>
          (monthDay > 0 ? monthDay : daysInMonth(dt.getUTCFullYear(), dt.getUTCMonth()) + monthDay + 1) === dt.getUTCDate()))) cands = [d + t];
    } else if (r.freq === "WEEKLY") {
      // the week (from WKST) that holds the start, then every interval-th week
      const s = dayOf(start), back = (new Date(s).getUTCDay() - r.wkst + 7) % 7;
      const wk = s - back * DAY + k * r.interval * 7 * DAY;
      const wds = r.byday.length ? r.byday.map((b) => b.wd) : [d0.getUTCDay()];
      for (let i = 0; i < 7; i++) {
        const d = wk + i * DAY;
        if (wds.includes(new Date(d).getUTCDay()) && (!r.bymonth.length || r.bymonth.includes(new Date(d).getUTCMonth() + 1))) cands.push(d + t);
      }
    } else if (r.freq === "MONTHLY") {
      const mi = m0 + k * r.interval, y = y0 + Math.floor(mi / 12), m = ((mi % 12) + 12) % 12;
      if (!r.bymonth.length || r.bymonth.includes(m + 1)) cands = monthDays({ year: y, monthIndex: m, rule: r, startDayOfMonth: dom0 }).map((d) => Date.UTC(y, m, d) + t);
    } else {
      const y = y0 + k * r.interval;
      const months = r.bymonth.length ? r.bymonth.map((x) => x - 1) : [m0];
      for (const m of months.sort((a, b) => a - b)) cands.push(...monthDays({ year: y, monthIndex: m, rule: r, startDayOfMonth: dom0 }).map((d) => Date.UTC(y, m, d) + t));
    }
    for (const c of selectPositions(cands, r.bysetpos)) {
      if (c < start) continue;
      if (untilOk && !untilOk(c)) return out;
      if (r.count !== null && emitted >= r.count) return out;
      emitted++;
      if (c >= to) return out;
      if (c >= from) out.push(c);
    }
  }
  return out;
}

// ------------------------------------------------------------------ join links

// (the service's own site or a subdomain of it: "evilzoom.us" is somebody else's)
const JOIN = [
  /https:\/\/teams\.microsoft\.com\/l\/meetup-join\/[^\s"<>]+/i,
  /https:\/\/teams\.microsoft\.com\/meet\/[^\s"<>]+/i,
  /https:\/\/teams\.live\.com\/meet\/[^\s"<>]+/i,
  /https:\/\/(?:[\w-]+\.)*zoom\.us\/(?:j|my|w)\/[^\s"<>]+/i,
  /https:\/\/meet\.google\.com\/[a-z]{3}-[a-z]{4}-[a-z]{3}/i,
  /https:\/\/[\w.-]+\.webex\.com\/[^\s"<>]+/i,
  /https:\/\/(?:[\w-]+\.)*whereby\.com\/[^\s"<>]+/i,
  /https:\/\/(?:[\w-]+\.)*gotomeeting\.com\/join\/[^\s"<>]+/i,
];

/** The first meeting link in any of these texts (Teams first, then Zoom, Meet…). */
export function joinLink(...texts: string[]): string {
  for (const re of JOIN) for (const t of texts) { const m = t?.match(re); if (m) return m[0].replace(/[>)\].,;]+$/, ""); }
  return "";
}

// ------------------------------------------------------------------ events

/** The meetings in [from, to) in an .ics file. */
export function eventsBetween(text: string, from: number, to: number): CalEvent[] {
  const root = parse(text);
  const cal = root.kids.find((k) => k.type === "VCALENDAR") ?? root;
  const vtz = new Map<string, TzPart[]>();
  for (const c of cal.kids) if (c.type === "VTIMEZONE") vtz.set(prop(c, "TZID")?.value ?? "", vtzParts(c));
  const calTz = prop(cal, "X-WR-TIMEZONE")?.value;

  const zoneOf = (p: Prop | undefined): Zone => {
    if (!p) return { kind: "local" };
    if (/Z$/.test(p.value.trim())) return { kind: "utc" };
    const id = p.params.TZID?.replace(/^\//, "");
    if (!id) return calTz && isIana(calTz) ? { kind: "iana", tz: calTz } : { kind: "local" };
    if (/^(utc|gmt|z|etc\/utc|tzone:\/\/microsoft\/utc)$/i.test(id)) return { kind: "utc" };
    if (isIana(id)) return { kind: "iana", tz: id };
    if (vtz.has(id) && vtz.get(id)!.length) return { kind: "vtz", parts: vtz.get(id)! };
    if (WINDOWS_ZONES[id]) return { kind: "iana", tz: WINDOWS_ZONES[id] };
    return { kind: "local" };
  };
  const instant = (p: Prop): number => {
    const w = parseWall(p.value);
    if (w.date) return toUtc(w.wall, { kind: "local" }); // all-day: midnight where you are
    return toUtc(w.wall, zoneOf(p));
  };

  const events = cal.kids.filter((c) => c.type === "VEVENT");
  // moved / cancelled single occurrences: UID → original start (utc) → the replacement
  const overrides = new Map<string, Map<number, Comp>>();
  for (const e of events) {
    const rid = prop(e, "RECURRENCE-ID");
    if (!rid) continue;
    const uid = prop(e, "UID")?.value ?? "";
    if (!overrides.has(uid)) overrides.set(uid, new Map());
    overrides.get(uid)!.set(instant(rid), e);
  }

  const out: CalEvent[] = [];
  const make = (e: Comp, start: number, end: number, allDay: boolean, uid: string, orig: number) => {
    if ((prop(e, "STATUS")?.value ?? "").toUpperCase() === "CANCELLED") return;
    if (end <= from || start >= to) return;
    const title = unescape(prop(e, "SUMMARY")?.value ?? "").trim() || "Meeting";
    const location = unescape(prop(e, "LOCATION")?.value ?? "");
    const busyProp = (prop(e, "X-MICROSOFT-CDO-BUSYSTATUS")?.value ?? "").toUpperCase();
    const busy = (prop(e, "TRANSP")?.value ?? "").toUpperCase() !== "TRANSPARENT" && busyProp !== "FREE";
    const url = joinLink(prop(e, "X-MICROSOFT-SKYPETEAMSMEETINGURL")?.value ?? "", prop(e, "X-GOOGLE-CONFERENCE")?.value ?? "",
      prop(e, "URL")?.value ?? "", location, unescape(prop(e, "DESCRIPTION")?.value ?? ""));
    out.push({ id: `${uid}@${orig}`, title, start, end, allDay, location, url, busy });
  };

  for (const e of events) {
    if (prop(e, "RECURRENCE-ID")) continue; // handled with its series
    const ds = prop(e, "DTSTART");
    if (!ds) continue;
    const uid = prop(e, "UID")?.value ?? `${ds.value}-${prop(e, "SUMMARY")?.value ?? ""}`;
    const sw = parseWall(ds.value);
    if (!Number.isFinite(sw.wall)) continue;
    const allDay = sw.date;
    const zone: Zone = allDay ? { kind: "local" } : zoneOf(ds);
    // length in wall time, so a 1-hour meeting stays 1 hour across DST changes
    let len = 0;
    const de = prop(e, "DTEND"), du = prop(e, "DURATION");
    if (de) {
      const ew = parseWall(de.value);
      len = de.params.TZID === ds.params.TZID && ew.utc === sw.utc && ew.date === sw.date ? ew.wall - sw.wall : instant(de) - toUtc(sw.wall, zone);
    }
    else if (du) len = parseDuration(du.value);
    else len = allDay ? DAY : 0;
    if (!(len >= 0)) len = 0;

    const rule = prop(e, "RRULE") ? parseRule(prop(e, "RRULE")!.value) : null;
    const ov = overrides.get(uid);
    const exdates = new Set<number>();
    for (const p of props(e, "EXDATE")) for (const v of p.value.split(",")) exdates.add(instant({ ...p, value: v }));

    let starts: Wall[];
    if (rule) {
      // look a little either side of the window in wall time (zones are at most ±14 h off)
      const pad = 2 * DAY;
      let untilOk: ((w: Wall) => boolean) | null = null;
      if (rule.until) {
        const u = parseWall(rule.until);
        if (u.utc) untilOk = (w) => toUtc(w, zone) <= u.wall;
        else if (u.date) untilOk = (w) => dayOf(w) <= u.wall;
        else untilOk = (w) => w <= u.wall;
      }
      starts = expandRule(sw.wall, rule, from - pad - len, to + pad, untilOk);
    } else starts = [sw.wall];
    for (const p of props(e, "RDATE")) for (const v of p.value.split(",")) { const w = parseWall(v); if (Number.isFinite(w.wall)) starts.push(w.utc ? w.wall + (sw.wall - toUtc(sw.wall, zone)) : w.wall); }

    for (const w of starts) {
      const orig = toUtc(w, zone);
      if (exdates.has(orig) || (allDay && [...exdates].some((x) => Math.abs(x - orig) < 1000))) continue;
      const moved = ov?.get(orig);
      if (moved) continue; // the override is added below
      make(e, orig, toUtc(w + len, zone), allDay, uid, orig);
    }
    // overrides of this series (moved occurrences), wherever they landed
    for (const [orig, oe] of ov ?? []) {
      const os = prop(oe, "DTSTART");
      if (!os) continue;
      const ow = parseWall(os.value);
      const oz: Zone = ow.date ? { kind: "local" } : zoneOf(os);
      const oe2 = prop(oe, "DTEND"), od = prop(oe, "DURATION");
      const start = toUtc(ow.wall, oz);
      const end = oe2 ? (parseWall(oe2.value).date ? toUtc(parseWall(oe2.value).wall, { kind: "local" }) : toUtc(parseWall(oe2.value).wall, zoneOf(oe2))) : start + (od ? parseDuration(od.value) : len);
      make(oe, start, end, ow.date, uid, orig);
    }
  }
  // series overrides whose master isn't in the file: show them as they are
  const masters = new Set(events.filter((e) => !prop(e, "RECURRENCE-ID")).map((e) => prop(e, "UID")?.value ?? ""));
  for (const [uid, m] of overrides) {
    if (masters.has(uid)) continue;
    for (const [orig, oe] of m) {
      const os = prop(oe, "DTSTART"); if (!os) continue;
      const ow = parseWall(os.value);
      const start = ow.date ? toUtc(ow.wall, { kind: "local" }) : toUtc(ow.wall, zoneOf(os));
      const oe2 = prop(oe, "DTEND");
      const end = oe2 ? (parseWall(oe2.value).date ? toUtc(parseWall(oe2.value).wall, { kind: "local" }) : toUtc(parseWall(oe2.value).wall, zoneOf(oe2))) : start;
      make(oe, start, end, ow.date, uid, orig);
    }
  }
  return out.sort((a, b) => a.start - b.start);
}

/** "PT1H30M", "P1D", "-PT15M" → ms */
function parseDuration(v: string): number {
  const m = v.trim().match(/^([+-])?P(?:(\d+)W)?(?:(\d+)D)?(?:T(?:(\d+)H)?(?:(\d+)M)?(?:(\d+)S)?)?$/);
  if (!m) return 0;
  const ms = ((+(m[2] ?? 0) * 7 + +(m[3] ?? 0)) * 24 * 3600 + +(m[4] ?? 0) * 3600 + +(m[5] ?? 0) * 60 + +(m[6] ?? 0)) * 1000;
  return m[1] === "-" ? -ms : ms;
}
