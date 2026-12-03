import { test } from "node:test";
import assert from "node:assert/strict";
import { lineAt, parseLrc, pickLyrics, searchQuery, songQuery } from "../src/services/lyrics.ts";

test("time-stamped lyrics are read, sorted, metadata dropped", () => {
  const l = parseLrc("[ar:Someone]\n[00:12.34] First line\n[00:05.00]Intro\r\n[01:02.5][02:10.00] Chorus\n[00:20.00]\nno stamp");
  assert.deepEqual(l, [
    { t: 5000, text: "Intro" }, { t: 12340, text: "First line" }, { t: 20000, text: "" },
    { t: 62500, text: "Chorus" }, { t: 130000, text: "Chorus" },
  ]);
});

test("the line at a moment", () => {
  const l = parseLrc("[00:05.00]a\n[00:10.00]b\n[00:15.00]c");
  assert.equal(lineAt(l, 4999), -1);
  assert.equal(lineAt(l, 5000), 0);
  assert.equal(lineAt(l, 12000), 1);
  assert.equal(lineAt(l, 99000), 2);
  assert.equal(lineAt([], 1000), -1);
});

test("what to search for", () => {
  assert.deepEqual(songQuery({ title: "Bohemian Rhapsody - Remastered 2011", artist: "Queen" }), { title: "Bohemian Rhapsody", artist: "Queen" });
  assert.deepEqual(songQuery({ title: "Rick Astley - Never Gonna Give You Up (Official Music Video)", artist: "Rick Astley" }), { title: "Never Gonna Give You Up", artist: "Rick Astley" });
  assert.deepEqual(songQuery({ title: "Blinding Lights (Official Audio)", artist: "TheWeekndVEVO" }), { title: "Blinding Lights", artist: "TheWeeknd" });
  assert.deepEqual(songQuery({ title: "Levitating (feat. DaBaby)", artist: "Dua Lipa" }), { title: "Levitating", artist: "Dua Lipa" });
  assert.deepEqual(songQuery({ title: "Adele - Hello", artist: "" }), { title: "Hello", artist: "Adele" });
  assert.deepEqual(songQuery({ title: "Shape of You", artist: "Ed Sheeran - Topic" }), { title: "Shape of You", artist: "Ed Sheeran" });
  assert.deepEqual(songQuery({ title: "Anti-Hero", artist: "Taylor Swift" }), { title: "Anti-Hero", artist: "Taylor Swift" }, "a hyphen inside a word isn't a split");
  // Apple Music: "Artist — Album" in the artist field
  assert.deepEqual(songQuery({ title: "Can I", artist: "Genevieve Stokes — Catching Rabbits - EP" }), { title: "Can I", artist: "Genevieve Stokes" });
  assert.deepEqual(songQuery({ title: "Song", artist: "Band - The Album", album: "The Album" }), { title: "Song", artist: "Band" });
  assert.deepEqual(songQuery({ title: "Song", artist: "Simon & Garfunkel", album: "Bookends" }), { title: "Song", artist: "Simon & Garfunkel" });
  assert.equal(searchQuery({ title: "Don't Stop Me Now", artist: "Queen" }), "search?track_name=Don't%20Stop%20Me%20Now&artist_name=Queen");
});

test("picks timed lyrics of the right length", () => {
  const hits = JSON.stringify([
    { trackName: "Song", duration: 300, syncedLyrics: "[00:01.00]long version" },
    { trackName: "Song", duration: 201, syncedLyrics: null, plainLyrics: "untimed" },
    { trackName: "Song", duration: 203, syncedLyrics: "[00:01.00]right one" },
    { trackName: "Song", duration: 200, instrumental: true, syncedLyrics: "[00:01.00]x" },
  ]);
  assert.equal(pickLyrics(hits, 201_000), "[00:01.00]right one");
  assert.equal(pickLyrics(hits, 0), "[00:01.00]right one", "no length known: closest to 0 is fine, any timed one");
  assert.equal(pickLyrics(hits, 100_000), null, "nothing within 4 s");
  const two = JSON.stringify([
    { artistName: "Someone Else", duration: 180, syncedLyrics: "[00:01.00]wrong song" },
    { artistName: "Genevieve Stokes", duration: 181, syncedLyrics: "[00:01.00]Can I?" },
  ]);
  assert.equal(pickLyrics(two, 180_000, "Genevieve Stokes — Catching Rabbits - EP"), "[00:01.00]Can I?", "title-only search: the artist must be named");
  assert.equal(pickLyrics(two, 180_000, "Nobody"), null);
  assert.equal(pickLyrics(null), null);
  assert.equal(pickLyrics("not json"), null);
  assert.equal(pickLyrics(JSON.stringify({ duration: 200, syncedLyrics: "[00:01.00]one" }), 200_000), "[00:01.00]one", "a single result works too");
});
