# Third-party software and models

Deskbud's installer doesn't include any of the items below, with one exception: tinyasr's code is part of Deskbud (its model isn't). The optional AI helpers ([docs/AI.md](docs/AI.md)) download them when you switch a helper on: Deskbud Mind from [its Hugging Face page](https://huggingface.co/nmnijilkhan/deskbud-mind), the rest from their original publishers. Each file is pinned to one version and checked against its SHA-256 before use.

| Component | Used for | Source | License |
|---|---|---|---|
| llama.cpp b13072 (Windows CPU build) | Runs the language models | [ggml-org/llama.cpp](https://github.com/ggml-org/llama.cpp) | MIT |
| Deskbud Mind, GGUF Q4_K_M | Every AI helper that uses a model | Ours, fine-tuned from [Qwen/Qwen3.5-2B](https://huggingface.co/Qwen/Qwen3.5-2B): [nmnijilkhan/deskbud-mind](https://huggingface.co/nmnijilkhan/deskbud-mind) | Apache-2.0 |
| Qwen3.5 2B vision projector (F16) | Reading pictures (Tidy, Find, Phone) | [Qwen/Qwen3.5-2B](https://huggingface.co/Qwen/Qwen3.5-2B), converted by [unsloth](https://huggingface.co/unsloth/Qwen3.5-2B-GGUF) | Apache-2.0 |
| Qwen3-Embedding 0.6B, GGUF Q8_0 | Find anything (search) | [Qwen/Qwen3-Embedding-0.6B-GGUF](https://huggingface.co/Qwen/Qwen3-Embedding-0.6B-GGUF) | Apache-2.0 |
| whisper.cpp b5907 (`whisper-bin-x64.zip`) | Voice notes for the phone assistant | [ggml-org/whisper.cpp](https://github.com/ggml-org/whisper.cpp) | MIT |
| sherpa-onnx 2.0.4 and ONNX Runtime (`org.k2fsa.sherpa.onnx.runtime.win-x64`) | Runs “Hey buddy”'s speech models | [k2-fsa/sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx), [microsoft/onnxruntime](https://github.com/microsoft/onnxruntime) | Apache-2.0, MIT |
| Parakeet TDT 0.6B v2, int8 | Understands what you say to him | [NVIDIA](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v2), [converted](https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8) to ONNX and quantized by k2-fsa | CC-BY-4.0 |
| tinyasr and its `en-es-it-pt` model | Listens for his name | [dkaraush/tinyasr](https://github.com/dkaraush/tinyasr), [models](https://huggingface.co/TelegramMessenger/TinyASR); our cut of the code is in [src-tauri/vendor/tinyasr](src-tauri/vendor/tinyasr) | Apache-2.0 |
| Silero VAD | Notices that someone is talking | [snakers4/silero-vad](https://github.com/snakers4/silero-vad) | MIT |
| Whisper `small` model (`ggml-small.bin`) | Voice notes for the phone assistant | [ggerganov/whisper.cpp](https://huggingface.co/ggerganov/whisper.cpp), from OpenAI's [Whisper](https://github.com/openai/whisper) | MIT |

Tools that Deskbud can install for you through winget (FFmpeg, pandoc, LibreOffice, yt-dlp) are separate programs under their own licenses. Deskbud doesn't include or redistribute them.

The brief's fun facts are English Wikipedia's "Did you know" hooks (CC BY 3.0, by Wikipedia's editors), from the [enwiki-did-you-know](https://huggingface.co/datasets/derenrich/enwiki-did-you-know) dataset.
