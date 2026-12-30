// His diary (src/buddy/diary.ts): one record per day, and the patterns he notices looking back.
import { test } from "node:test";
import assert from "node:assert/strict";
import { Diary, recall, fondness, dateKey, KEEP_DAYS, type DayRec } from "../src/buddy/diary.ts";
import { Lines } from "../src/buddy/lines.ts";
import { LINES } from "../src/buddy/lines.data.ts";

const HOURS = { start: 9 * 60, end: 18 * 60 };
/** local time on day `d` of December 2026 (Dec 7 is a Monday) */
const at = (d: number, h: number, m = 0) => new Date(2026, 11, d, h, m).getTime();

/** A working day: in at `inH`, out at `outH`, with some counts. */
function workDay(diary: Diary, d: number, inH: number, outH: number, n: Record<string, number> = {}, song = "") {
  for (let t = at(d, Math.floor(inH), (inH % 1) * 60); t <= at(d, Math.floor(outH), (outH % 1) * 60); t += 15 * 60_000) diary.seen(t);
  for (const [k, v] of Object.entries(n)) diary.note(k, at(d, 12), v);
  if (song) diary.song(song, at(d, 11));
}

test("a day's record: first and last time you were around, counts, songs", () => {
  const D = new Diary();
  D.seen(at(7, 9, 12)); D.seen(at(7, 17, 40)); D.seen(at(7, 8, 55));
  D.note("pet", at(7, 10)); D.note("pet", at(7, 11)); D.song("Lo-fi beats", at(7, 10)); D.song("Lo-fi beats", at(7, 14));
  const r = D.days[0];
  assert.equal(r.d, dateKey(at(7, 12)));
  assert.equal(r.first, 8 * 60 + 55);
  assert.equal(r.last, 17 * 60 + 40);
  assert.equal(r.n.pet, 2);
  assert.equal(r.songs["Lo-fi beats"], 2);
  D.seen(at(8, 9));
  assert.equal(D.days.length, 2, "a new day starts a new record");
});

test("the clock going back finds the day's record instead of starting a second one", () => {
  const D = new Diary();
  D.seen(at(7, 23, 50));
  D.seen(at(8, 0, 30));          // clock jumps forward past midnight…
  D.note("pet", at(7, 23, 55));  // …and back again
  assert.deepEqual(D.days.map((r) => r.d), [dateKey(at(7, 12)), dateKey(at(8, 12))]);
  assert.equal(D.days[0].n.pet, 1);
  D.seen(at(6, 22));             // a day before everything: kept in date order
  assert.equal(D.days[0].d, dateKey(at(6, 12)));
});

test("keeps 60 days, oldest dropped; bad saved data is ignored", () => {
  const D = new Diary();
  for (let i = 0; i < 70; i++) D.seen(new Date(2026, 9, 1 + i, 10).getTime());
  assert.equal(D.days.length, KEEP_DAYS);
  assert.equal(new Diary({ days: [null, { d: 5 }] as any }).days.length, 0);
  assert.equal(new Diary(null).days.length, 0);
});

test("a song's list stays small: the day's most played survive", () => {
  const D = new Diary();
  for (let i = 0; i < 20; i++) for (let k = 0; k <= i; k++) D.song(`song ${i}`, at(7, 10));
  const s = D.days[0].songs;
  assert.equal(Object.keys(s).length, 12);
  assert.ok("song 19" in s && !("song 0" in s));
  D.song("brand new", at(7, 11));
  assert.ok("brand new" in D.days[0].songs, "a new song gets in even when the list is full");
});

test("late nights: counted over the week, and compared with last week", () => {
  const D = new Diary();
  for (const d of [1, 2, 3]) workDay(D, d, 9, 21);          // last week: three late ones
  for (const d of [7, 8]) workDay(D, d, 9, 17.5);           // this week: on time…
  workDay(D, 9, 9, 20.5);                                   // …one late
  workDay(D, 10, 9, 21.25);                                 // and today, late again
  const f = recall(D.days, at(10, 21, 15), HOURS);
  assert.equal(f.lateWeek, 2);
  assert.equal(f.lateLastWeek, 3);
  assert.equal(f.yLate, true);
});

test("you're in early: compared with your usual weekday start", () => {
  const D = new Diary();
  for (const d of [1, 2, 3, 4, 7, 8]) workDay(D, d, 9.5, 17);
  D.seen(at(9, 8, 15));
  const f = recall(D.days, at(9, 8, 20), HOURS);
  assert.equal(f.startDiff, -75);
  const fresh = recall(new Diary().days, at(9, 8, 20), HOURS);
  assert.equal(fresh.startDiff, null, "no idea yet with too few days");
});

test("streak: consecutive days together, broken by a gap", () => {
  const D = new Diary();
  for (const d of [1, 2, 4, 5, 6, 7, 8]) workDay(D, d, 9, 17);
  assert.equal(recall(D.days, at(8, 12), HOURS).streak, 5);
  assert.equal(recall(D.days, at(8, 12), HOURS).gapDays, 1);
});

test("song of the week: played on 3+ days", () => {
  const D = new Diary();
  workDay(D, 7, 9, 17, {}, "Daydream");
  workDay(D, 8, 9, 17, {}, "Something else");
  workDay(D, 9, 9, 17, {}, "Daydream");
  workDay(D, 10, 9, 17, {}, "Daydream");
  assert.equal(recall(D.days, at(10, 15), HOURS).favSong, "Daydream");
  assert.equal(recall(D.days, at(10, 15), HOURS).yTopSong, "Daydream");
});

test("a rough yesterday and a week of focus", () => {
  const D = new Diary();
  for (const d of [7, 8, 9, 10]) workDay(D, d, 9, 17, { deep: 1 });
  workDay(D, 10, 9, 17, { stuck: 3, pet: 7 });
  D.seen(at(11, 9));
  const f = recall(D.days, at(11, 9, 5), HOURS);
  assert.equal(f.yStuck, 3);
  assert.equal(f.yPets, 7);
  assert.equal(f.deepWeek, 4);
});

test("night shifts don't count as late", () => {
  const D = new Diary();
  workDay(D, 7, 9, 23);
  assert.equal(recall(D.days, at(7, 23), { start: 20 * 60, end: 4 * 60 }).lateWeek, 0);
});

test("from diary to words: the line that comes out", () => {
  const D = new Diary();
  for (const d of [1, 2, 3, 4]) workDay(D, d, 9, 17);
  for (const d of [7, 8, 9]) workDay(D, d, 9, 21);
  workDay(D, 10, 9, 21);
  const f = { ...recall(D.days, at(10, 21), HOURS), late: true, phase: "over", dow: 4, music: false };
  const p = new Lines(LINES).pick("recall", f, at(10, 21));
  assert.equal(p?.text, "That's 4 late nights this week. I've been keeping count.");
});

test("he learns what you like: favourites grow with pets, up to ×1.5", () => {
  const f = fondness({ juggle: 0, read: 6, nap: 40 });
  assert.equal(f.juggle, 1);
  assert.equal(f.read, 1.25);
  assert.equal(f.nap, 1.5);
});

test("privacy: paused notes nothing; forgetting a day or everything", () => {
  const D = new Diary();
  workDay(D, 7, 9, 17, { pet: 2 });
  workDay(D, 8, 9, 17);
  D.on = false;
  D.seen(at(9, 10)); D.note("pet", at(9, 10)); D.song("x", at(9, 10));
  assert.equal(D.days.length, 2, "nothing recorded while paused");
  const arr = D.days;
  D.forget(dateKey(at(7, 12)));
  assert.deepEqual(D.days.map((r) => r.d), [dateKey(at(8, 12))]);
  D.forget();
  assert.equal(D.days.length, 0);
  assert.equal(D.days, arr, "cleared in place, so the saved memory sees it");
});

test("an empty diary says nothing in particular", () => {
  const f = recall([] as DayRec[], at(7, 10), HOURS);
  assert.equal(f.streak, 0);
  assert.equal(f.lateWeek, 0);
  assert.equal(f.favSong, "");
  assert.equal(new Lines(LINES).pick("recall", { ...f, late: false, phase: "early", dow: 2, music: true, known: 0 }, at(7, 10)), null);
});
