# Automations: research and plan

24 December 2026. Nothing here is built yet.

**The goal:** say "when this happens, do that" once, in your own words, and Deskbud does it every time.

## The answer

Yes, it's possible, and about half of it exists already. But Mind can't do it alone, and it shouldn't be asked to.

- **Mind should be used once, when you make the automation.** It turns your words into steps, he reads them back, and you say yes.
- **Plain code should run it after that.** It waits for the moment and does the same saved steps each time. That is faster, uses no model memory while waiting, and can't change its mind.

No tool makes this perfect. On OSWorld-Pro, a hard test of desktop tasks, the best open model finishes 55% ([paper](https://arxiv.org/pdf/2609.24890)), and those models are far bigger than Mind. Saved steps with a check after each one are how a small model gets reliable.

## What I measured

36 made-up requests, given to Mind r9 on this PC with a made-up screen. Nothing was carried out.

| Test | Result |
|---|---|
| Only the "do" half ("open Spotify") | 30 of 36 right. When it was at least 80% sure: 20 of 21 |
| The whole sentence ("when my call ends, open Spotify") | 27 of 33 came back as something to do **now**, 8 of them at least 80% sure |
| Asking Mind which kind of event it is, with four examples | 20 of 36 right |
| Time for each answer | About 2.5 s; 4.6 s for the event question |

"Right" means the right actions in the right order. I didn't score every detail: "type today's date" counted, though it would type those words.

What follows from this:

1. **There's probably a bug today.** "When I lock the PC, pause the music" came back as "pause", 100% sure. From reading `voice.rs` and `agent.rs`, nothing stops it: voice acts at 80%, the phone at 60%. I haven't tried it by voice. Sending and shutting down still ask first.
2. **Code should split the sentence and recognise the event.** Mind gets only the "do" half, which it already knows.
3. **This doesn't need round 10.** None of Mind's training data has a "when X, do Y" request, but with the split it doesn't need any. I'd leave Saturday's run as it is.

## What's there and what's missing

| Part | Already in Deskbud | Missing |
|---|---|---|
| **When** | `watch.rs`: 11 events (download done, app closes, words on screen, battery, charger, call ends, someone at the PC, PC goes quiet) | They fire once, end after a day, allow 8 at most, and only tell you |
| **Repeat** | Reminders: every day, on weekdays, every 2 hours | They only show a message |
| **Do** | About 100 actions: apps, windows, tabs, files, sound, settings, email, chats, calls | A way to run them from an event instead of from your voice |
| **Safety** | Asks before sending, deleting and power; stops when you touch the mouse; Esc twice; remote desktops blocked | Rules for when nobody is there to answer |
| **Seeing them** | – | A list to switch off, edit, test, and see what ran |

## How it should work

**You say:** "When a PDF called invoice lands in Downloads, move it to Taxes and tell me."

**He shows a card:**

> **When** a PDF with "invoice" in its name lands in Downloads
> **Do** 1. Move it to Documents › Taxes  2. Tell you
> **Turn on** · **Try it now** · **Change**

- Anything missing, he asks once: "Which Anna?"
- The same card works by voice, by typing and from Telegram.
- When one runs, he acts it out and says what he did, with **Undo** where that's possible.

### Rules in code, not in the prompt

1. **An event is a change, not a state.** "When the battery is below 20" fires once as it crosses, not every 5 seconds. A [CHI 2019 study](https://doi.org/10.1145/3290605.3300782) found ten kinds of mistake in rules like these, and that they make rules harder for people to predict.
2. **One run at a time.** If it fires again mid-run, the new one is skipped and noted. This is [Home Assistant's default](https://www.home-assistant.io/docs/automation/modes/).
3. **No loops.** What an automation does can't set off another one, and there's a limit per hour. After three failures in a row it switches itself off and tells you.
4. **Two kinds of steps:**
   - *In the background*: files, sound, settings, notifications, Telegram. These run any time.
   - *On screen*: clicking and typing. These need the PC unlocked and your hands off the keyboard, so they wait for that. He says so when you make one.
5. **Check, don't guess.** Each step checks that it worked. If the screen isn't what it expects, he stops and asks. [EchoPath](https://arxiv.org/pdf/2609.16635) replays saved runs only when the screen matches, and got 87–93% success with over 90% less model use.
6. **What it reads is never an order.** Text from a mail or page can fill a gap ("tell me the subject"), but never choose a person, an address or a new step.
7. **Sending asks each time**, on the PC or your phone, unless you allowed that automation (see the question at the end). Deleting only means the Recycle Bin. Paying is never automated.

### Your example: "if this is done, open Gmail and send a mail"

This works with what's there. He opens Gmail with the mail filled in and asks before he presses Send, as he does now. It needs a browser that's signed in and an unlocked PC.

To send with the PC locked he'd need a Google sign-in. The send-only permission [needs Google's review but not the paid security check](https://developers.google.com/workspace/gmail/api/auth/scopes); reading mail is in the stricter group. I'd leave this out at first.

## The events

**Ready in the first version** (Deskbud already detects these): a time or repeat, download done, a new screenshot, app opens or closes, call starts or ends, battery and charger, lock and unlock, away and back, USB stick in, internet down or back, words appear in a window, Claude finishes or needs you, GitHub checks fail or a review is asked for, a meeting is about to start, focus round ends, something copied.

**New ones worth adding:**

| Event | How | Note |
|---|---|---|
| A message or mail from someone | Windows' own notifications | The best addition: works for any app that shows notifications, with no sign-in. It worked in the December test for meetings. Microsoft's page only describes packaged apps, so test on a clean PC. It sees only what the notification shows |
| A file lands in any folder | Windows' folder watching | Needs a full re-check when [Windows drops changes](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-readdirectorychangesw) |
| Headphones, second screen, Wi-Fi network, Bluetooth device | Windows device events | "When I get to the office" is really the Wi-Fi |
| A hotkey, or "Hey buddy, work mode" | Already there | Makes an automation a one-word command |
| Wake the PC at a time | [Task Scheduler](https://learn.microsoft.com/en-us/windows/win32/taskschd/taskschedulerschema-waketorun-settingstype-element) | It wakes but stays locked, so background steps only |

For comparison, [Keyboard Maestro](https://wiki.keyboardmaestro.com/Triggers) on the Mac has about 40 triggers. For Power Automate on Windows I found hotkeys and schedules, but no built-in "file arrived" or "window opened"; I couldn't confirm that they don't exist.

## Being the one app for the desktop

You can't pre-build every action. Three things cover the rest:

1. **Show him once.** You do a task, he records which buttons and boxes by name (not by position), you mark what changes each time, and he can repeat it. [AppAgent-Claw](https://arxiv.org/pdf/2606.05171) did this with no model at all while repeating: 50 of 50 runs, though on one Mac with five tasks. For Deskbud this is the answer to "any app".
2. **Connect to other apps' tools (MCP).** Windows is getting [a built-in list of these](https://blogs.windows.com/windowsdeveloper/2025/11/18/ignite-2025-furthering-windows-as-the-premier-platform-for-developers-governed-by-security/), still in preview. Worth doing once it's released.
3. **Run a script of yours.** For developers: only a file you picked yourself, never one Mind wrote.

Everyday actions I didn't find in the code, best first:

- **Workspaces:** save which windows are open and where, then "work mode" brings them all back
- **PDF:** merge, split, make smaller
- **Clean up:** duplicates and big old files, always with undo
- **Many files at once:** rename, resize or convert everything in a folder
- **Startup apps:** see them and switch them off

## What makes it Deskbud's

"If this then that" is not new. These parts are, because he lives on the desktop:

- **He notices.** "You've opened Teams, Outlook and VS Code at nine, four days running. Shall I?" One yes makes the automation. The activity tracker already keeps which apps you use; the pattern-spotting is new.
- **He picks the moment.** He knows when you're in a call, typing or focusing, and waits.
- **You see it happen.** He carries the file and holds up the sign, instead of something running unseen.
- **You make them from your phone**, and approve a send there too.
- **It stays on the PC.** No account, no cloud.

## The order to build it

| Step | What you get | Done when |
|---|---|---|
| **1. Stop the wrong "now"** | "When…", "every…", "if…" and "after…" are never done at once. Until step 2 he says he can't yet | The 36 requests plus new ones: none acts at once |
| **2. The core** | The ready events and background steps, the card, the list, Try it now, the history. By voice, typing and Telegram | At least 95% of 150 new requests, written by someone who hasn't seen the code, give the right card or a question. None gives a wrong card without asking |
| **3. On-screen steps** | Your Gmail example, chats, waiting for unlock and hands off | 20 real automations, 10 runs each |
| **4. Messages and mail** | "When Priya messages me…" | Works on a clean PC with WhatsApp, Teams, Outlook and Gmail |
| **5. He notices, and workspaces** | Suggestions, "work mode" | You keep more suggestions than you dismiss |
| **6. Show him once** | Any app | 5 apps, still working after the window is moved or resized |

Step 2 already makes a good release. Step 6 is the biggest and least certain.

## For you to decide

**Should an automation ever send without asking?** I'd say yes, but only if you switch it on for that one automation, and both the person and the exact words are fixed when you make it. Anything with text he read somewhere always asks.
