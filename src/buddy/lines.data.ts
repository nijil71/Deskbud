// Everything he says on his own, tagged with when it fits (see lines.ts for how one is picked).
// Facts available (brain.ts → lineFacts):
//   hour 0–24 · phase (before/start/early/mid/late/wrap/over/night) · dow 0 Sun … 6 Sat · mode work|chill
//   app code|office|browser|video|teams|mail|terminal|files|other · work (state.ts: deep, stuck, …)
//   energy 0–1 · valence −1–1 · fun/social/curiosity/rest 0–1 · lowest (the emptiest need)
//   music (bool) · song · late (bool) · name · days (days together) · weather rain|snow|sun|cloud|storm · temp
//   today's counts: coffees naps reads explores visits plays pets tossed covered stuckTimes storms
//   r (for reactions: fresh/again/fedUp/ignore) · onWindow · multiScreen
// Tone: he's small, dry and lives on your taskbar. Each line is about something he sees, does or remembers.
// No pep talk, no health tips (his breaks do that), no emoji, never guilt-trippy: a line that would fit on
// a mug doesn't belong here. {name} lines only show when you've set a name.
import type { Line } from "./lines";

/** Every fact brain.lineFacts() provides (+ r for reactions). tests/lines.test.ts checks each line only uses these. */
export const FACT_KEYS = [
  "hour", "phase", "dow", "mode", "app", "work", "energy", "valence", "fun", "social", "curiosity", "rest", "lowest",
  "music", "song", "late", "name", "days", "weather", "temp", "coffees", "naps", "reads", "explores", "visits", "plays",
  "pets", "tossed", "covered", "stuckTimes", "storms", "onWindow", "multiScreen", "r",
  // from the diary (diary.ts recall): looking back over your days together
  "streak", "startDiff", "lateWeek", "lateLastWeek", "yLate", "yPets", "yStuck", "stuckWeek", "deepWeek", "petsWeek",
  "favSong", "favNow", "yTopSong", "gapDays", "known",
];

/** How likely he is to say anything at all at each moment (then the hourly budget still applies). */
export const CHANCE: Record<string, number> = {
  muse: 0.45, quip: 1, recall: 1, coffee: 0.45, "read.doze": 0.7, "nap.wake": 0.5, "explore.arrive": 0.35, visit: 0.5,
  workAlong: 0.3, "play.done": 0.35, covered: 1, tossed: 0.8, unstuck: 0.8, switchStorm: 0.6, musicStopped: 0.5,
};

export const LINES: Line[] = [
  // ------------------------------------------------------------ quip: now and then, about his own small life down there
  { c: "quip", t: "The clock is my nearest neighbour. Never says hello." },
  { c: "quip", t: "Your pointer has walked further than I have today." },
  { c: "quip", t: "I like it here. Good view." },
  { c: "quip", t: "Someone keeps opening windows up there." },
  { c: "quip", t: "It's quiet down here when you're thinking." },
  { c: "quip", t: "I could move your icons around. I won't. I could, though." },
  { c: "quip", t: "I'm flat, so I only have one good side. This one." },
  { c: "quip", t: "I practised falling over earlier. Went well." },
  { c: "quip", t: "Typing sounds like rain from down here." },
  { c: "quip", t: "My desk, my chair and my bed are all the same taskbar." },
  { c: "quip", t: "The Recycle Bin and I don't talk." },
  { c: "quip", t: "One laptop, one mug, one book. That's me moved in." },
  { c: "quip", t: "If you lose your pointer, I'm usually looking at it." },
  { c: "quip", t: "You can pick me up, you know. I don't mind." },
  { c: "quip", t: "I walked past the Start button. Didn't press it." },
  { c: "quip", t: "My hair isn't styled. It came like this." },
  { c: "quip", t: "The glasses are real. Without them I'd walk into the clock." },
  { c: "quip", t: "*counts your icons* …lost count. Starting again." },
  { c: "quip", t: "*hums, stops, forgets how it went*" },
  { c: "quip", t: "I'm about as tall as a paragraph." },
  { c: "quip", t: "Nobody's ever asked what I do all day. It's this." },
  { c: "quip", t: "I can't reach the volume. I've tried." },
  { c: "quip", t: "If a window needs holding up, I'm not strong enough." },
  { c: "quip", t: "I've read the same page four times. Good page." },
  { c: "quip", t: "Morning, {name}. I was here first.", when: { phase: "start" } },
  { c: "quip", t: "You're here. I can stop pretending to be busy.", when: { phase: "start" } },
  { c: "quip", t: "Too early for me to be useful. Give me a minute.", when: { phase: { in: ["start", "early"] } } },
  { c: "quip", t: "Lunch soon? I can guard the desk.", when: { hour: { gte: 11.5, lt: 13.5 } } },
  { c: "quip", t: "This is the hour when I walk into things.", when: { hour: { gte: 14.5, lt: 16 } } },
  { c: "quip", t: "Halfway. I've been watching the clock for both of us.", when: { phase: "mid" } },
  { c: "quip", t: "The afternoon's always longer down here.", when: { phase: "mid" } },
  { c: "quip", t: "The clock's getting to the good numbers.", when: { phase: "late" } },
  { c: "quip", t: "Leave yourself a note about where you stopped. I'll sit on it.", when: { phase: "wrap" } },
  { c: "quip", t: "I'm packing my mug.", when: { phase: "wrap" } },
  { c: "quip", t: "Nearly done? I'm asking for my legs.", when: { phase: { in: ["late", "wrap"] } } },
  { c: "quip", t: "It's late. Even the clock looks tired.", when: { late: true } },
  { c: "quip", t: "I'm yawning. That's a hint.", when: { late: true } },
  { c: "quip", t: "You've switched windows a lot today. My neck hurts.", when: { storms: { gte: 2 } } },
  { c: "quip", t: "I'm not in your meeting. I'm just standing near it.", when: { app: "teams" } },
  { c: "quip", t: "Folders inside folders. Do they ever end?", when: { app: "files" } },
  { c: "quip", t: "If it's a missing bracket again, I saw nothing.", when: { app: "code", hour: { gte: 13 } } },
  { c: "quip", t: "From down here, code looks like stairs.", when: { app: "code" } },
  { c: "quip", t: "Some of these tabs have been here longer than me.", when: { app: "browser" } },
  { c: "quip", t: "I've never had an email. Is it nice?", when: { app: "mail" } },
  { c: "quip", t: "I'd help with the document, but I only know small words.", when: { app: "office" } },
  { c: "quip", t: "The blinking square is waiting for you.", when: { app: "terminal" } },
  { c: "quip", t: "Monday. I slept standing up.", when: { dow: 1, phase: { in: ["start", "early"] } } },
  { c: "quip", t: "Monday, {name}. I won't tell if you start slowly.", when: { dow: 1, phase: "start" } },
  { c: "quip", t: "Wednesday. You can see both weekends from here.", when: { dow: 3 } },
  { c: "quip", t: "Thursday keeps trying to be Friday.", when: { dow: 4 } },
  { c: "quip", t: "It's Friday. I've already put my book away.", when: { dow: 5 }, once: "day" },
  { c: "quip", t: "Friday afternoon. Don't start anything with a login page.", when: { dow: 5, phase: { in: ["mid", "late", "wrap"] } } },
  { c: "quip", t: "It's the weekend. I'm only here because you are.", when: { dow: { in: [0, 6] } }, once: "day" },
  { c: "quip", t: "It's raining on your side. Dry in here.", when: { weather: "rain" } },
  { c: "quip", t: "It's snowing. Go and look, then tell me about it.", when: { weather: "snow" } },
  { c: "quip", t: "Thunder. I'm standing behind your window.", when: { weather: "storm" } },
  { c: "quip", t: "Sunny out there. I only get the wallpaper.", when: { weather: "sun", phase: { in: ["early", "mid"] } } },
  { c: "quip", t: "{temp}° out there. I'm staying in the computer.", when: { temp: { gte: 30 } } },
  { c: "quip", t: "{temp}° out. My mug's doing overtime.", when: { temp: { lte: 3 } } },
  { c: "quip", t: "I know this one. I don't know the words.", when: { music: true } },
  { c: "quip", t: "My foot started tapping by itself.", when: { music: true, valence: { gt: 0.5 } } },
  { c: "quip", t: "A week on your taskbar. I know where the lumps are.", when: { days: { gte: 7, lt: 9 } }, once: "ever" },
  { c: "quip", t: "I moved in a month ago. Nobody's asked for rent.", when: { days: { gte: 30, lt: 33 } }, once: "ever" },
  { c: "quip", t: "{pets} head rubs today. My hair's never going back.", when: { pets: { gte: 5 } }, once: "day" },
  { c: "quip", t: "That's {coffees} coffees. My mug is very small, though.", when: { coffees: { gte: 3 } }, once: "day" },
  { c: "quip", t: "I've walked your taskbar {explores} times today. It's the same.", when: { explores: { gte: 4 } }, once: "day" },
  { c: "quip", t: "You haven't looked down here in ages. Carry on.", when: { work: "deep" } },
  { c: "quip", t: "Long one, {name}. I've been leaning on things for hours.", when: { phase: { in: ["wrap", "over"] }, energy: { lt: 0.5 } } },

  // ------------------------------------------------------------ recall: things he's noticed over the days (diary.ts)
  // Each at most once a day. Nothing here fits until he's known you a few days.
  { c: "recall", t: "That's {lateWeek} late nights this week. I've been keeping count.", when: { late: true, lateWeek: { gte: 3 } }, once: "day" },
  { c: "recall", t: "You finished late yesterday too. Shall we leave on time?", when: { phase: { in: ["late", "wrap"] }, yLate: true }, once: "day" },
  { c: "recall", t: "Last week you stayed late {lateLastWeek} times. This week, {lateWeek}.", when: { dow: { in: [4, 5] }, lateWeek: { lte: 1 }, lateLastWeek: { gte: 3 } }, once: "day" },
  { c: "recall", t: "You finished on time every day this week.", when: { dow: 5, lateWeek: 0, known: { gte: 7 } }, once: "day" },
  { c: "recall", t: "You're early. I wasn't dressed.", when: { phase: { in: ["start", "early"] }, startDiff: { lte: -45 } }, once: "day" },
  { c: "recall", t: "Later than usual. I kept the taskbar warm.", when: { phase: { in: ["start", "early"] }, startDiff: { gte: 60 } }, once: "day" },
  { c: "recall", t: "Same time as always. I set my clock by you.", when: { phase: "start", startDiff: { gte: -10, lte: 10 } }, once: "day", w: 0.5 },
  { c: "recall", t: "Yesterday was a fight. Today hasn't done anything yet.", when: { phase: { in: ["start", "early"] }, yStuck: { gte: 2 } }, once: "day" },
  { c: "recall", t: "Stuck {stuckWeek} times this week. And here you still are.", when: { dow: { in: [4, 5] }, stuckWeek: { gte: 4 } }, once: "day" },
  { c: "recall", t: "{deepWeek} days this week you forgot I was here. In a good way.", when: { dow: 5, deepWeek: { gte: 3 } }, once: "day" },
  { c: "recall", t: "You rubbed my head {yPets} times yesterday. Just saying.", when: { phase: { in: ["start", "early"] }, yPets: { gte: 6 } }, once: "day" },
  { c: "recall", t: "{petsWeek} head rubs this week. I have a favourite spot now.", when: { dow: { in: [4, 5] }, petsWeek: { gte: 25 } }, once: "day" },
  { c: "recall", t: "{streak} days in a row, you and me.", when: { streak: { in: [5, 10, 15, 20, 30, 50, 75, 100] } }, once: "day" },
  { c: "recall", t: "“{favSong}” again. I know when it gets loud now.", when: { favNow: true }, once: "day" },
  { c: "recall", t: "Still got “{yTopSong}” in my head from yesterday.", when: { music: false, phase: { in: ["start", "early"] } }, once: "day", w: 0.4 },
  { c: "recall", t: "You were gone {gapDays} days. I finished the book.", when: { gapDays: { gte: 4 }, phase: { in: ["start", "early"] } }, once: "day" },

  // ------------------------------------------------------------ muse: a thought bubble while pottering about
  { c: "muse", t: "Hmm…", thought: true },
  { c: "muse", t: "What was I doing?", thought: true },
  { c: "muse", t: "Left foot, then right foot.", thought: true },
  { c: "muse", t: "Where did I put my book?", thought: true },
  { c: "muse", t: "*sigh*", thought: true, when: { valence: { lt: -0.15 } } },
  { c: "muse", t: "Bored… bored… juggling? Juggling.", thought: true, when: { lowest: "fun", fun: { lt: 0.4 } } },
  { c: "muse", t: "Need something to do…", thought: true, when: { lowest: "fun", fun: { lt: 0.35 } } },
  { c: "muse", t: "What's at the other end of the taskbar?", thought: true, when: { lowest: "curiosity", curiosity: { lt: 0.45 } } },
  { c: "muse", t: "What's on the other screen right now?", thought: true, when: { lowest: "curiosity", multiScreen: true } },
  { c: "muse", t: "What are they working on?", thought: true, when: { lowest: "social", social: { lt: 0.5 } } },
  { c: "muse", t: "My hair's very tidy today. Too tidy.", thought: true, when: { social: { lt: 0.3 }, pets: 0 } },
  { c: "muse", t: "So… sleepy…", thought: true, when: { energy: { lt: 0.35 } } },
  { c: "muse", t: "My legs are tired. They're very short.", thought: true, when: { rest: { lt: 0.3 } } },
  { c: "muse", t: "Someone up there should eat soon.", thought: true, when: { phase: "early", hour: { gte: 11.5, lt: 13 } } },
  { c: "muse", t: "Shh. They're concentrating.", thought: true, when: { work: "deep" } },
  { c: "muse", t: "Nice view from up here.", thought: true, when: { onWindow: true } },
  { c: "muse", t: "Don't look down.", thought: true, when: { onWindow: true } },
  { c: "muse", t: "Friday. I can smell it.", thought: true, when: { dow: 5 } },
  { c: "muse", t: "The rain sounds nice.", thought: true, when: { weather: "rain" } },
  { c: "muse", t: "Should be in bed. Both of us.", thought: true, when: { late: true } },
  { c: "muse", t: "That's {covered} windows on my head today.", thought: true, when: { covered: { gte: 2 } } },

  // ------------------------------------------------------------ coffee (by the clock)
  { c: "coffee", t: "Coffee. Careful, it's hot." },
  { c: "coffee", t: "This mug holds about three drops." },
  { c: "coffee", t: "Coffee first. Then we'll see.", when: { phase: "start" } },
  { c: "coffee", t: "First one of the day. Don't talk to me yet.", when: { phase: "start", coffees: 1 } },
  { c: "coffee", t: "This one's to stay upright.", when: { phase: "mid" } },
  { c: "coffee", t: "Second coffee. The first one didn't take.", when: { coffees: 2 } },
  { c: "coffee", t: "Third coffee. Don't tell anyone.", when: { coffees: 3 } },
  { c: "coffee", t: "Coffee number {coffees}. My hands are doing their own thing.", when: { coffees: { gte: 4 } } },
  { c: "coffee", t: "Coffee this late? Make mine decaf.", when: { late: true } },
  { c: "coffee", t: "I'm holding the mug. The mug's holding me.", when: { energy: { lt: 0.35 } } },
  { c: "coffee", t: "Rain and coffee. I'm not moving for a bit.", when: { weather: "rain" } },
  { c: "coffee", t: "I'm only holding it to warm my hands.", when: { temp: { lte: 8 } } },
  { c: "coffee", t: "Want some, {name}? It's a very small mug.", when: { social: { lt: 0.6 } } },
  { c: "coffee", t: "Friday coffee. I'm drinking it slowly.", when: { dow: 5 } },
  { c: "coffee", t: "Monday coffee. I filled it to the top.", when: { dow: 1 } },

  // ------------------------------------------------------------ reading, dozing off over the book
  { c: "read.doze", t: "Wha— I was reading! Definitely reading." },
  { c: "read.doze", t: "Huh? I'm up. I'm up." },
  { c: "read.doze", t: "Don't tell me how it ends. I was asleep." },
  { c: "read.doze", t: "Dozed off again. It's the after-lunch chapter.", when: { phase: "mid" } },
  { c: "read.doze", t: "That's the page I fell asleep on last time.", when: { reads: { gte: 2 } } },
  { c: "read.doze", t: "I should read in bed. You should be in one.", when: { late: true } },

  // ------------------------------------------------------------ waking from a nap
  { c: "nap.wake", t: "I wasn't sleeping. I was resting my eyes." },
  { c: "nap.wake", t: "Did I snore?" },
  { c: "nap.wake", t: "Did I miss anything?" },
  { c: "nap.wake", t: "How long was I out?" },
  { c: "nap.wake", t: "Better. I can feel my feet again.", when: { energy: { gt: 0.5 } } },
  { c: "nap.wake", t: "Still sleepy. Five more minutes?", when: { energy: { lt: 0.35 } } },
  { c: "nap.wake", t: "Second nap today. I'm getting good at it.", when: { naps: { gte: 2 } } },
  { c: "nap.wake", t: "Dreamt about juggling. I dropped everything.", when: { fun: { lt: 0.5 } } },
  { c: "nap.wake", t: "Oh, you're still working. Go to bed, {name}.", when: { late: true } },
  { c: "nap.wake", t: "I sleep better when it rains.", when: { weather: "rain" } },

  // ------------------------------------------------------------ arriving somewhere new
  { c: "explore.arrive", t: "Ooh, what's over here?" },
  { c: "explore.arrive", t: "I live here now." },
  { c: "explore.arrive", t: "Same taskbar, different view." },
  { c: "explore.arrive", t: "This corner's mine. I've stood in it." },
  { c: "explore.arrive", t: "Just checking the edges.", when: { mode: "work" } },
  { c: "explore.arrive", t: "It looked the same last time too.", when: { explores: { gte: 3 } } },
  { c: "explore.arrive", t: "Long walk. I'll sit here a while.", when: { rest: { lt: 0.4 } } },
  { c: "explore.arrive", t: "What does that icon do?", when: { curiosity: { lt: 0.2 } } },

  // ------------------------------------------------------------ coming over to keep you company
  { c: "visit", t: "Hi. Don't get up." },
  { c: "visit", t: "Mind if I sit here for a bit?" },
  { c: "visit", t: "Came to see what you're up to." },
  { c: "visit", t: "It's dull over there.", when: { social: { lt: 0.4 } } },
  { c: "visit", t: "Lonely at the other end, {name}.", when: { social: { lt: 0.25 } } },
  { c: "visit", t: "Rough one? I'll just sit here.", when: { work: "stuck" } },
  { c: "visit", t: "Still stuck? Tell me about it. I'm good at nodding.", when: { work: "stuck", stuckTimes: { gte: 2 } } },
  { c: "visit", t: "Ooh, code. I'll just watch.", when: { app: "code" } },
  { c: "visit", t: "What are we reading?", when: { app: "browser" } },
  { c: "visit", t: "More emails? I'll sit with you.", when: { app: "mail" } },
  { c: "visit", t: "Still here, {name}? Me too.", when: { late: true } },
  { c: "visit", t: "It's Friday. I'm allowed to stand around.", when: { dow: 5 } },

  // ------------------------------------------------------------ working along on his little laptop
  { c: "workAlong", t: "I'll work too. Budge up." },
  { c: "workAlong", t: "Me too. Very busy. Important things." },
  { c: "workAlong", t: "You write it, I'll nod.", when: { app: "code" } },
  { c: "workAlong", t: "Mine compiles. It's one line.", when: { app: "code" } },
  { c: "workAlong", t: "I'm writing too. It's a shopping list.", when: { app: "office" } },
  { c: "workAlong", t: "I typed “ls”. Nothing but me in here.", when: { app: "terminal" } },
  { c: "workAlong", t: "I'll type quietly.", when: { work: "deep" } },

  // ------------------------------------------------------------ after playing
  { c: "play.done", t: "Phew. That was fun." },
  { c: "play.done", t: "Did you see that? Tell me you saw that." },
  { c: "play.done", t: "I'll stop there, while it went well." },
  { c: "play.done", t: "Okay, I need a sit down.", when: { rest: { lt: 0.35 } } },
  { c: "play.done", t: "That's {plays} times today. I'm getting better.", when: { plays: { gte: 3 } } },
  { c: "play.done", t: "Nobody saw me drop that. Right?", w: 0.6 },

  // ------------------------------------------------------------ reactions (senses.ts)
  { c: "covered", t: "Hey! I was standing there.", when: { r: "fresh" } },
  { c: "covered", t: "Ow. Window.", when: { r: "fresh" } },
  { c: "covered", t: "Excuse me, coming through!", when: { r: "fresh" } },
  { c: "covered", t: "Again?!", when: { r: "again" } },
  { c: "covered", t: "I'm starting to think you're doing this on purpose.", when: { r: "again" } },
  { c: "covered", t: "Hey, at least warn me first!", when: { r: "fresh", covered: { gte: 3 } } },

  { c: "tossed", t: "Hey! I'm not a frisbee!", when: { r: "fedUp" } },
  { c: "tossed", t: "My head's still spinning.", when: { r: "fedUp" } },
  { c: "tossed", t: "Okay, okay, enough!", when: { r: "fedUp" } },
  { c: "tossed", t: "Again! Again!", when: { r: "ignore" } },
  { c: "tossed", t: "Wheee! Okay, this is fun now.", when: { r: "ignore" } },

  { c: "unstuck", t: "There it is!" },
  { c: "unstuck", t: "It moved! What did you do?" },
  { c: "unstuck", t: "I had my eyes shut. Is it fixed?" },
  { c: "unstuck", t: "That's {stuckTimes} you've beaten today.", when: { stuckTimes: { gte: 2 } } },
  { c: "unstuck", t: "Got it, {name}? Got it." },

  { c: "switchStorm", t: "So many windows. I'm dizzy." },
  { c: "switchStorm", t: "Wait, which one are we on?" },
  { c: "switchStorm", t: "Lost something? I didn't take it." },
  { c: "switchStorm", t: "I'll just look at the floor until you're done.", when: { work: { in: ["working", "deep"] } } },

  { c: "musicStopped", t: "Aww, I liked that one." },
  { c: "musicStopped", t: "Hey, I was dancing to that!" },
  { c: "musicStopped", t: "It stopped. Was it me?" },
  { c: "musicStopped", t: "Quiet, then. I can do quiet.", when: { app: { in: ["code", "office", "terminal"] } } },
];
