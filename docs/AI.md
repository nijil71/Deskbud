# AI helpers

Deskbud works fine without any AI, and it ships with all of it switched off. You can turn on only the helpers you want. By default they run on a small model on your own PC, or you can point them at any model you like.

Turn them on in the welcome window (the **AI helpers** step) or later in **Settings → AI**. Switching a helper on is the only click: if it needs a model that isn't on your PC yet, it downloads in the background, and the buddy tells you when it's ready.

## The helpers

| Helper | What it does | What it reads | Default model |
|---|---|---|---|
| **Text actions** | Select text anywhere and press <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>R</kbd>: rephrase it, make it polite or shorter, explain or summarise it. | Only the text you selected, when you press the keys. | Small (2B) |
| **Fix where I'm typing** | <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>F</kbd> fixes the spelling and grammar of the box you're typing in. | The text in that box, when you press the keys. | Small (2B) |
| **Fix typos as I type** | Obvious typos are fixed as you type. <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>F</kbd> turns it off and on. | The word you just typed, in memory only. Password boxes and Deskbud's own windows are skipped. | None: Windows' spell checker |
| **Better writing** | Text actions and fixes use the bigger model: better results, a little slower. | As above. | Big (4B) |
| **Tidy folders with AI** | When none of the tidy rules fits a file, the model reads the start of it and picks a folder. | The start of each file it sorts, and pictures with the picture reader, only while tidying. | Big (4B) + picture reader |
| **Find anything** | Reads your documents and pictures while you're away, so you can search them by what's in them. | Documents, Desktop, Downloads and Pictures. Files with secret-sounding names (passwords, keys, `.env`) are skipped, and anything that looks like a token is hidden before it's stored. The index stays on your PC. | Big (4B) + picture reader + search model |
| **Phone assistant** *(experimental)* | Does what you ask from Telegram, voice notes included: send a file, look something up, open an app, change a setting. | Your messages to your own bot. While it works on a task, the windows and screen it needs. | Big (4B) + picture reader + voice |
| **Start the writing model early** *(experimental)* | Loads the writing model while you type in apps where you use text actions, so the first answer comes sooner. | Which app is in front. | — |

## Downloads, disk and memory

Turning a helper on downloads only what it needs and what isn't on your PC already. Everything comes straight from the original publishers (GitHub and Hugging Face), at a fixed version. Each file is checked against its SHA-256 before it's used. Downloads resume after a restart, and you can pause them or remove them in **Settings → AI → Downloads**.

| Pack | What it is | Download | Used by |
|---|---|---|---|
| The AI engine | [llama.cpp](https://github.com/ggml-org/llama.cpp) b13072, CPU build | 26 MB | Every helper that uses a model |
| The writing model | [Qwen3.5 2B](https://huggingface.co/Qwen/Qwen3.5-2B), Q4_K_M | 1.3 GB | Text actions, Fix where I'm typing |
| The bigger model | [Qwen3.5 4B](https://huggingface.co/Qwen/Qwen3.5-4B), IQ4_XS | 2.5 GB | Better writing, Tidy, Find, Phone |
| The picture reader | Qwen3.5 4B vision projector, F16 | 670 MB | Tidy, Find, Phone |
| The search model | [Qwen3-Embedding 0.6B](https://huggingface.co/Qwen/Qwen3-Embedding-0.6B-GGUF), Q8_0 | 640 MB | Find |
| Voice | [whisper.cpp](https://github.com/ggml-org/whisper.cpp) b5907 and its `small` model | 500 MB | Phone (voice notes) |

Files go to `%LOCALAPPDATA%\Deskbud\llm\` (and `whisper\`).

While a helper works, the model takes about **2 GB** of memory for writing and **3.5–4 GB** with the bigger model. It stops when it's been idle a while (3 minutes for writing, 15 for the bigger model) and gives the memory back. The bigger-model helpers need a PC with at least 8 GB of RAM. Below that they say so and don't switch on, unless you choose your own model for them.

Everything runs on the CPU, at low priority, so a build or a call always comes first.

## Use your own model

In **Settings → AI → Models**, each kind of work (Writing, Files and phone, Search) can use:

- **Deskbud's model**: the default, downloaded as above.
- **A .gguf file**: any GGUF model on your PC, run with the same engine.
- **A model server on this PC**: [Ollama](https://ollama.com) (`http://localhost:11434/v1`), [LM Studio](https://lmstudio.ai) (`http://localhost:1234/v1`), a llama.cpp server (`http://localhost:8080/v1`), or anything else that speaks the OpenAI chat API.
- **A cloud API**: any OpenAI-compatible service, or Anthropic, with your own key.

**Test** sends one short prompt and shows how fast the model answered and whether it can see pictures. Without pictures, Find indexes names and text only and the phone assistant doesn't look at the screen.

> **A cloud model means your text leaves your PC.** The text you select, the files being tidied or indexed, and your phone messages go to the service you chose, under its privacy terms. Settings says so next to the choice.

API keys are never stored in Deskbud's settings. Each is encrypted with Windows DPAPI for your Windows account (`%LOCALAPPDATA%\Deskbud\keys\`), and it's only ever sent to the service it's for.

## Safety rules for the phone assistant

- Only your own linked Telegram chat is obeyed.
- Looking runs straight away. Anything that changes something (closing, deleting, sending, restarting, a PowerShell command that isn't read-only) asks you first with ✅ / ❌.
- **Remote desktops are off-limits.** Remote Desktop, Windows App, Citrix, Omnissa/VMware Horizon and Amazon WorkSpaces windows are never clicked, typed into, read or pictured, and no screenshot is taken while one is open. What's inside them is someone else's computer.
- It never types into password boxes, and it never turns Wi-Fi off or switches on airplane mode (that would cut your phone off).
- **Stop at any time:** send `cancel` or `/stop` and a running task stops before its next step. Turning **Phone assistant** off in Settings → AI does the same.
- Its log (`%LOCALAPPDATA%\Deskbud\agent\agent.log`) has tokens and keys hidden.

## Turn it all off

**Settings → AI → AI helpers** switches everything off at once. When off, Deskbud registers no AI hotkeys, starts no model, reads no files for the index and downloads nothing. To free the disk space too, press **Remove** on each download.

## For developers

The code is in `src-tauri/src/ai/` (Rust) and `src/ai/` (TypeScript). The main files are:

- `aicfg.rs`: which helpers are on, kept in `%LOCALAPPDATA%\Deskbud\ai.json`;
- `models.rs` and `models.json`: the download manifest and the downloader;
- `engine.rs`: runs llama-server;
- `provider.rs`: GGUF, local servers and cloud APIs.

CI never downloads a model. Tests that need one are `#[ignore]` and say how to run them.
