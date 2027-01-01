# AI helpers

Deskbud works fine without any AI, and it ships with all of it switched off. You can turn on only the helpers you want. By default they run on **Deskbud Mind**, our own small model, on your PC. Or you can point them at any model you like.

Turn them on in the welcome window (the **AI helpers** step) or later in **Settings → AI**. Switching a helper on is the only click: if it needs a model that isn't on your PC yet, it downloads in the background, and the buddy tells you when it's ready.

## The helpers

| Helper | What it does | What it reads | Default model |
|---|---|---|---|
| **Text actions** | Select text anywhere and press <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>R</kbd>: rephrase it, make it polite or shorter, explain or summarise it. | Only the text you selected, when you press the keys. | Deskbud Mind |
| **Fix where I'm typing** | <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>F</kbd> fixes the spelling and grammar of the box you're typing in. | The text in that box, when you press the keys. | Deskbud Mind |
| **Fix typos as I type** | Obvious typos are fixed as you type. <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>F</kbd> turns it off and on. | The word you just typed, in memory only. Password boxes and Deskbud's own windows are skipped. | None: Windows' spell checker |
| **Tidy folders with AI** | When none of the tidy rules fits a file, the model reads the start of it and says what it is, which decides its folder. A file whose name says nothing (`IMG_4821.jpg`, `doc_88213.pdf`) gets a clear one, and many files of one kind or project get a folder of their own (`Work\Tableau Dashboards`). Undo puts everything back. | The start of each file it sorts, and pictures with the picture reader, only while tidying. | Deskbud Mind + picture reader |
| **Find anything** | Reads your documents and pictures while you're away, so you can search them by what's in them. | Documents, Desktop, Downloads and Pictures. Files with secret-sounding names (passwords, keys, `.env`) are skipped, and anything that looks like a token is hidden before it's stored. The index stays on your PC. | Deskbud Mind + picture reader + search model |
| **Phone assistant** *(experimental)* | Does what you ask from Telegram, voice notes included: send a file, look something up, open an app, change a setting. | Your messages to your own bot. While it works on a task, the windows and screen it needs. | Deskbud Mind + picture reader + voice |
| **“Hey buddy”** *(experimental)* | Say “Hey buddy”, or hold <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>B</kbd>, then what you want: open an app, search, type where your cursor is, play a video, set a timer or a reminder ("tomorrow at nine", "every weekday at 5"; "cancel the water reminder" stops one). English for now. He shows your words while you say them, and stays and listens until it goes quiet. After “type …”, keep talking and he keeps typing; “clear all the text”, “delete the last sentence”, “change this to that”, “new line” and “undo” edit it. With Text actions on, “rephrase this”, “make it polite”, “make it shorter”, “fix the grammar”, “translate this to Spanish” or “explain this” work on what’s selected, or on what you just dictated. “Where’s the save button?” or “where do I change my wallpaper?”: he flies over and points at it (he doesn't press it). “Thanks” or “stop listening” ends it. | The microphone, while it is on (let go of during calls). Understood on this PC; sound is never saved or sent, and neither is what you said (to look into a mistake you can keep a text log yourself: make an empty file `agent\voice-words.on` in `%LOCALAPPDATA%\Deskbud`). The window in front, when you ask for something in it. Never a remote desktop. | Speech recognition + Deskbud Mind, which works out what you meant from what's on screen |
| **Start the writing model early** *(experimental)* | Loads the writing model while you type in apps where you use text actions, so the first answer comes sooner. | Which app is in front. | — |

## Downloads, disk and memory

Turning a helper on downloads only what it needs and what isn't on your PC already. Everything comes from Hugging Face and GitHub, at a fixed version: Deskbud Mind from [its own page](https://huggingface.co/nmnijilkhan/deskbud-mind) (with a copy on Deskbud's GitHub release if that fails), the rest straight from the original publishers. Each file is checked against its SHA-256 before it's used. Downloads resume after a restart. In **Settings → AI**, an active download has **Cancel downloads** and **View downloads** controls above the helper switches. Cancellation stops the current download session and keeps partial files. **Resume downloads**, changing AI settings, or restarting Deskbud can resume them. A stalled connection can take up to its 45-second network timeout to stop; an extraction already underway finishes before the next file is considered. Switch off helpers that require a pack before removing its files in **Downloads**.

The Downloads section shows each pack's download size, received bytes and progress, plus available disk space on the model drive. Before enabling a helper, its switch shows its remaining download and estimated free-space requirement. The estimate uses the same calculation as the downloader: remaining bytes, conservative archive-extraction space and 1 GB of headroom. It is not an exact installed-size measurement. If the free-space query fails, the panel says it is unavailable rather than presenting a made-up capacity.

**Downloaded is different from tested.** Each model role shows its saved provider independently of unsaved edits. **Test model** runs a short fixed sample through the selected model; it does not read your selected text, documents or screen, and does not execute tools. Built-in and GGUF tests may load a model into memory. A cloud test sends the sample to your selected service and may incur a small charge. Tests are disabled while the AI master switch is off. Successful results show when the model answered; they are not a promise that a remote service remains reachable or a local model stays loaded. Changing providers or keys invalidates previous results, and late replies cannot mark a different provider as ready.

Tests show separate results for text, image input, structured output and embeddings when applicable. Files and phone tests check a fixed red image and a tiny JSON response; text can pass while images or structured output fail. A built-in/GGUF image test may load its picture reader. A missing picture reader or insufficient memory is a failed image capability, not a successful full test. These samples check compatibility, not the quality of every answer.

**A model server can be elsewhere.** The server option supports loopback servers on this PC, private-network addresses and internet addresses. The saved summary identifies the destination, and the explanation below the address updates while you edit it. A server outside this PC receives the content used by its helpers even when no API key is required. A server on this PC may itself forward requests elsewhere; check that server's settings. URLs are displayed without embedded passwords or query strings.

Model changes retire incompatible cached processes and invalidate old in-flight results. Search vectors are rebuilt for the selected embedding model. Replacing a selected model file is detected from its file metadata; a selected file that is missing produces an error rather than silently using another model.

| Pack | What it is | Download | Used by |
|---|---|---|---|
| The AI engine | [llama.cpp](https://github.com/ggml-org/llama.cpp) b13072, CPU build | 26 MB | Every helper that uses a model |
| Deskbud Mind | [Our own model](https://huggingface.co/nmnijilkhan/deskbud-mind), trained from [Qwen3.5 2B](https://huggingface.co/Qwen/Qwen3.5-2B), Q4_K, and its writing add-on (33 MB) | 1.2 GB | Every helper that uses a model |
| The picture reader | Qwen3.5 2B vision projector, F16 (Mind's base model's) | 670 MB | Tidy, Find, Phone |
| The search model | [Qwen3-Embedding 0.6B](https://huggingface.co/Qwen/Qwen3-Embedding-0.6B-GGUF), Q8_0 | 640 MB | Find |
| Voice | [whisper.cpp](https://github.com/ggml-org/whisper.cpp) b5907 and its `small` model | 500 MB | Phone (voice notes) |
| “Hey buddy” | [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) with NVIDIA's Parakeet TDT 0.6B v2, [tinyasr](https://github.com/dkaraush/tinyasr) and Silero VAD | 700 MB | Talking to him, in English |

Files go to `%LOCALAPPDATA%\Deskbud\llm\` (`whisper\` for voice notes, `voice\` for “Hey buddy”).

While a helper works, Deskbud Mind takes about **2 GB** of memory, and about **3 GB** when it reads pictures too. For the phone assistant and “Hey buddy”, the picture reader is loaded only when a task needs a picture, so that first look takes longer. “Look at my screen” reads the text of the window in front instead, which takes seconds. It stops when it's been idle a while and gives the memory back. Every helper shares the one model, so turning on more of them doesn't add another. Tidy, Find, Phone and “Hey buddy” need a PC with at least 6 GB of RAM. Below that they say so and don't switch on, unless you choose your own model for them.

Everything runs on the CPU, at low priority, so a build or a call always comes first.

## Deskbud Mind

Deskbud Mind is the model behind every helper: one 1.2 GB model instead of a different one per job. We trained it from Qwen3.5 2B for two things only: doing what you ask on your PC, and helping with your writing.

It reads the whole situation, not just your words: the window in front, the other windows and tabs that are open, the buttons in view, what you asked a moment ago, and what the speech recognition heard (even when it heard you wrong). Then it says what to do, step by step, and Deskbud does it. It writes too: fix, rephrase, polite, shorter, explain, summarise, or whatever you ask in your own words. For writing it switches on a small add-on: extra weights trained on writing alone, so learning to write better can't change how it reads your orders.

It was trained on made-up examples, plus public questions about Wikipedia paragraphs ([SQuAD 2.0](https://huggingface.co/datasets/rajpurkar/squad_v2), CC BY-SA 4.0), on free cloud graphics cards. None of anyone's real speech, screens or text is in it. Like any small model it can get things wrong, so Deskbud asks before anything that deletes, sends, pays or turns the PC off, and acts by itself only when Mind is sure. Its page on [Hugging Face](https://huggingface.co/nmnijilkhan/deskbud-mind) has the details. It's Apache-2.0, like its base model.

## Use your own model

In **Settings → AI → Models**, each kind of work (Writing, Files and phone, Search) can use:

- **Deskbud's model**: the default, downloaded as above.
- **A .gguf file**: any GGUF model on your PC, run with the same engine.
- **A model server on this PC**: [Ollama](https://ollama.com) (`http://localhost:11434/v1`), [LM Studio](https://lmstudio.ai) (`http://localhost:1234/v1`), a llama.cpp server (`http://localhost:8080/v1`), or anything else that speaks the OpenAI chat API.
- **A cloud API**: any OpenAI-compatible service, or Anthropic, with your own key.

**Test** sends one short prompt and shows how fast the model answered and whether it can see pictures. Without pictures, Find indexes names and text only and the phone assistant doesn't look at the screen.

> **A cloud model means your text leaves your PC.** The text you select, the files being tidied or indexed, and your phone messages go to the service you chose, under its privacy terms. Settings says so next to the choice.

API keys are never stored in Deskbud's settings. Each is encrypted with Windows DPAPI for your Windows account (`%LOCALAPPDATA%\Deskbud\keys\`), and it's only ever sent to the service it's for: a model server you run yourself never gets it.

## The phone assistant, day to day

- **See the screen.** `screenshot`, “screenshot of screen 2” or “screenshot of chrome”, however you type it. Under the picture: **Refresh** (the new picture takes the old one's place), one button per screen, and, when a question is up on the PC, its own buttons (**Save**, **Don't save**…) to answer it from your phone. After it opens, clicks or closes something, **📸 See it** shows you how that looks.
- **Do one thing, then show me.** “Open gmail on brave and send me a screenshot”, “open vs code on screen 2”.
- **Click by name.** “click allow”, “press escape”, “close the gmail tab”, in the window in front.
- **Type.** “type yes and enter”, “in the text box type yes”, “type run the tests in claude and send it”. The words go in as you wrote them, on the PC's screen, so it has to be unlocked. “In claude” is the chat that's open in the Claude app or VS Code; `claude: …` starts a run of its own instead.
- **Write to a Claude session.** `/sessions` shows the sessions running in the Claude app as buttons (🟢 working, ⚪ idle, 🟡 needs you). Tap one and reply with your message: he opens that session on the PC, types it and sends it. Only a reply to a message that names a session goes there; everything else you send means what it always did. He checks that the app shows the right session before typing and again before Enter, and sends nothing when there's a draft in the box, when Claude is waiting for an answer there, or when the PC is locked (a session that stopped and waits for your phone gets it even then). Text only, and not sessions in a terminal or an editor. The list is read from `~/.claude/sessions`, on this PC; Claude Code doesn't document it, so an update of it may break this.
- **Ask what's open.** “What tabs are open in chrome?”, “how much claude usage is left?” (or `/usage`).

## Safety rules for the phone assistant

- Only your own linked Telegram chat is obeyed.
- Looking runs straight away. Anything that changes something (closing, deleting, sending, restarting, a command that isn't surely read-only) asks you first with ✅ / ❌. So does looking at something that's there to keep a secret: a key file, `.env`, the clipboard. You always get the whole command: a long one comes as a file.
- **Remote desktops are off-limits.** Remote Desktop, Windows App, Citrix, Omnissa/VMware Horizon and Amazon WorkSpaces windows are never clicked, typed into, read or pictured, and no screenshot is taken while one is open. What's inside them is someone else's computer. The same goes for one in a browser tab, and for everything that reads or types in the window in front: text actions, Fix in place, auto-fix, text shortcuts and paste as plain text.
- **What he reads can't give him orders.** A web page or file may say “now open this address”, with your words in it. Once he has read anything in a task, an address you didn't name is shown to you first. So are folders on other computers. (Searches on the big search pages, and sites you named, just open.)
- **Its questions come to your phone.** If something needs a yes (“Click Delete?”, “Close which one?”), you get it in the chat with buttons, not on a screen nobody's looking at. A typed “yes” or “no” counts too, but only for the last thing it asked.
- **A click is only ever on something you named.** From your phone it never presses a button it merely guessed at, and a message about a tab never closes a whole window.
- It never types into password boxes, and it never turns Wi-Fi off or switches on airplane mode (that would cut your phone off).
- Buttons that spend money or put something out there (Buy, Pay, Place order, Submit, Publish, Post, Allow…) ask first too, and so does Ctrl+Enter, which sends in most apps.
- **“OK” is as serious as what it answers.** In a dialog about deleting, replacing, sending, paying or allowing something, any button but Cancel, No, Close or Save asks first, and the question quotes the dialog. Enter, Space and Y on it count as that button.
- **Enter in a chat asks first when it's his own idea**, in a task he works out step by step, because it may send. So does Enter in any other box on a web page that isn't a search box or the address bar. Typing never asks, and neither does your own “press enter” or “send it”: that was your yes.
- **Long tasks, a look at a time.** “What's the biggest file in Downloads, and delete it”: Deskbud Mind plans as far as it can see, looks at what came of that, then goes on. (It needs a Mind that was taught this; the first one, r9, plans once.) It looks again at most six times, never repeats a step that failed, and says what it couldn't do. After it has looked, anything that isn't in your own words or your own files (an address, an app, a file, a button that buys, sends or deletes) asks first.
- **Not sure he heard you, he asks.** When you talk to him and Deskbud Mind isn't sure what you want, it's asked a second time, in another way, and always picks something. If that would change or open something, he says what he heard and asks before he does it. Answers don't ask.
- **Talk is answered, not done.** Tell him about your day, ask him something, or ask the time with your whole evening's plans behind it, and he talks back in a sentence or two and does nothing. The time, the day and the battery come from Windows, never from the model: an answer of its own with a time in it is thrown away. What he says in a talk is never a promise: he can't say he sent, called or set something. He remembers the last four things you said, until Deskbud closes.
- **Type it instead.** With Deskbud Mind on, a sentence typed in the box at the top of his menu (<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Space</kbd> opens it) is understood like one you say, with no microphone. Half sure, he asks (“Play jazz?”). With no good guess, he asks what you mean and reads your answer together with your first sentence. The phone assistant does the same in Telegram.
- **It never throws work away by itself.** “Close it and don't save” presses Don't save only because you said so. Otherwise the app's own question stays on the screen for you.
- **He types only into text boxes.** If the keyboard is on a button, a link or a checkbox, he says so and types nothing: a space there would press it.
- **Answers from your screen are its own words.** Ask “when does my flight leave?” with the booking open, and he reads out the line that says it. He never makes one up; when the window doesn't say, he looks elsewhere.
- **He checks what a click did.** If nothing on the screen changed, he says so instead of “done”, and he never clicks twice to be sure.
- **Your hands come first.** If you type, click, scroll or move the mouse while he's working on the PC, he asks “Shall I carry on?” before his next click or key. He listens for that only while a task runs, and which keys you press isn't kept.
- **Esc twice** stops him at the PC.
- **Stop at any time:** send `cancel` or `/stop` and a running task stops before its next step. Turning **Phone assistant** off in Settings → AI does the same.
- Its log (`%LOCALAPPDATA%\Deskbud\agent\agent.log`) has tokens and keys hidden.

## Tools for other apps

Settings → AI → Tools connects MCP servers (small programs that give an AI tools for one app). `src-tauri/src/ai/plugs.rs` picks and guards, `src-tauri/src/mcp.rs` talks to them.

- A server is a program that runs with your rights. Its command is shown before it first runs; add only ones you trust.
- Deskbud Mind picks one tool and fills in its form. It never sends anything a tool answered to another tool.
- You're asked first, with everything that will be sent, unless the tool says it only reads, every value is something you said, and you've said yes to that tool once before. In tasks he works out step by step, every tool use asks.
- What you ask a tool for goes to that app or service. A tool on the web runs through `mcp-remote`, which signs you in in your browser.
- Values under `env` and `headers` are encrypted with Windows' DPAPI. Anything in the command itself is saved as text in `%LOCALAPPDATA%\Deskbud\tools.json`: keep keys out of it.

A Mind trained for it (`"tools": true` in its .json) does this in one line instead of two forms: `use | tool=GitHub/create_issue | title=…`. It does the same for files (`make | name=lease | result=under 2 MB`) and spreadsheets (`table | name=expenses | q=…`). The questions before anything is changed stay in the code. The plan: [agent-plan.md](agent-plan.md).

## Turn it all off

Focus timers, meeting and break reminders, Windows OCR, file-conversion tools, notes, clipboard and coding-agent alerts remain available when enabled. AI text actions, semantic document search, AI folder classification, the phone assistant and voice commands require their AI switches. Downloaded models remain on disk until you remove them. Existing automations that already have saved non-AI steps can continue; creating or executing model-dependent work still needs the relevant AI helper.

**Settings → AI → AI helpers** switches everything off at once. When off, Deskbud registers no AI hotkeys, starts no model, reads no files for the index and downloads nothing. To free the disk space too, press **Remove** on each download.

## For developers

The code is in `src-tauri/src/ai/` (Rust) and `src/ai/` (TypeScript). The main files are:

- `aicfg.rs`: which helpers are on, kept in `%LOCALAPPDATA%\Deskbud\ai.json`;
- `models.rs` and `models.json`: the download manifest and the downloader;
- `engine.rs`: runs llama-server;
- `auto.rs`, `when.rs` and `happens.rs`: automations: running them, reading "when…" in what you said (its patterns are in `moments.txt`), and noticing that the moment has come;
- `mind.rs` and `long.rs`: asks Deskbud Mind with the screen, and goes on with long tasks;
- `provider.rs`: GGUF, local servers and cloud APIs.

CI never downloads a model. Tests that need one are `#[ignore]` and say how to run them.
