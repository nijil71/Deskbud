// Sing-along, the pure part: tidy up what the player says is playing into a lyrics search, pick
// the right result from LRCLIB (a free, open lyrics database), and read its time-stamped lyrics.
// No imports, so tests/lyrics.test.ts can run it. The live part (when to sing) is in main.ts.

export interface Lyric { t: number; text: string; }
export interface Song { title: string; artist: string; album?: string; durMs?: number; }

/** "[01:02.50] words" lines (a line may carry several stamps) → sorted lines; metadata tags dropped. */
export function parseLrc(lrc: string): Lyric[] {
  const out: Lyric[] = [];
  for (const raw of lrc.split(/\r?\n/)) {
    const stamps = [...raw.matchAll(/\[(\d{1,3}):(\d{1,2}(?:[.:]\d{1,3})?)\]/g)];
    if (!stamps.length) continue;
    const text = raw.slice(stamps.at(-1)!.index! + stamps.at(-1)![0].length).trim();
    for (const s of stamps) out.push({ t: Math.round((+s[1] * 60 + +s[2].replace(":", ".")) * 1000), text });
  }
  return out.sort((a, b) => a.t - b.t);
}

/** The line being sung at `ms` (-1 before the first). */
export function lineAt(lines: Lyric[], ms: number): number {
  let lo = 0, hi = lines.length - 1, at = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (lines[mid].t <= ms) { at = mid; lo = mid + 1; } else hi = mid - 1;
  }
  return at;
}

const NOISE = /\s*[([](?:[^)\]]*\b(?:official|video|audio|lyrics?|visuali[sz]er|remaster(?:ed)?|hd|4k|explicit|clean|mv|m\/v)\b[^)\]]*)[)\]]/gi;

/** What to search for: video-site titles ("Artist - Song (Official Video)", channel "ArtistVEVO")
 *  and album extras ("- Remastered 2011", "(feat. X)") are trimmed off. */
export function songQuery(s: Song): { title: string; artist: string } {
  let title = s.title.replace(NOISE, "").replace(/\s*\((?:feat|ft|with)\.?\s[^)]*\)/gi, "").replace(/\s+-\s+(?:\d{4}\s+)?remaster(?:ed)?.*$/i, "").trim();
  // Apple Music reports "Artist — Album" as the artist
  let artist = s.artist.replace(/\s+—\s+.*$/, "");
  if (s.album) for (const sep of [" — ", " - ", " – "]) if (artist.endsWith(sep + s.album)) artist = artist.slice(0, -(sep + s.album).length);
  artist = artist.replace(/\s*-\s*Topic$/i, "").replace(/VEVO$/i, "").replace(/\s+Official$/i, "").trim();
  const dash = title.match(/^(.+?)\s+[-–—]\s+(.+)$/);
  // "Artist - Song" in the title: when the player's artist is empty, a channel name, or that same artist
  if (dash && (!artist || dash[1].toLowerCase().includes(artist.toLowerCase()) || artist.toLowerCase().includes(dash[1].toLowerCase()) || /records|music|channel/i.test(artist))) {
    artist = dash[1].trim();
    title = dash[2].trim();
  }
  title = title.replace(/\s*\|.*$/, "").trim(); // "Song | Album" from some video titles
  return { title, artist };
}

/** The LRCLIB search for a song (passed to the lrclib command). */
export function searchQuery(s: Song): string {
  const q = songQuery(s);
  return `search?track_name=${encodeURIComponent(q.title)}${q.artist ? `&artist_name=${encodeURIComponent(q.artist)}` : ""}`;
}

interface Hit { trackName?: string; artistName?: string; duration?: number; syncedLyrics?: string | null; instrumental?: boolean; }

/** The best time-stamped lyrics among LRCLIB's results: closest length to the song (within 4 s
 *  when the player says how long it is). Plain, untimed lyrics are no use for singing along.
 *  `artistIn`: only results whose artist appears in this (the player's raw artist field). */
export function pickLyrics(json: string | null, durMs = 0, artistIn = ""): string | null {
  let hits: Hit[];
  try { const v = JSON.parse(json ?? "null"); hits = Array.isArray(v) ? v : v ? [v] : []; } catch { return null; }
  const raw = artistIn.toLowerCase();
  const ok = hits.filter((h) => h.syncedLyrics && !h.instrumental && (!raw || (!!h.artistName && raw.includes(h.artistName.toLowerCase()))));
  const near = durMs > 0 ? ok.filter((h) => h.duration && Math.abs(h.duration * 1000 - durMs) <= 4000) : ok;
  near.sort((a, b) => Math.abs((a.duration ?? 0) * 1000 - durMs) - Math.abs((b.duration ?? 0) * 1000 - durMs));
  return near[0]?.syncedLyrics ?? null;
}
