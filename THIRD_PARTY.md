# Third-party software and models

Deskbud's installer doesn't include any of the items below. The optional AI helpers ([docs/AI.md](docs/AI.md)) download them from their original publishers when you switch a helper on. Each file is pinned to one version and checked against its SHA-256 before use.

| Component | Used for | Source | License |
|---|---|---|---|
| llama.cpp b13072 (Windows CPU build) | Runs the language models | [ggml-org/llama.cpp](https://github.com/ggml-org/llama.cpp) | MIT |
| Qwen3.5 2B, GGUF Q4_K_M | Writing help | [Qwen/Qwen3.5-2B](https://huggingface.co/Qwen/Qwen3.5-2B), quantised by [unsloth](https://huggingface.co/unsloth/Qwen3.5-2B-GGUF) | Apache-2.0 |
| Qwen3.5 4B, GGUF IQ4_XS, and its vision projector (F16) | Better writing, Tidy, Find, Phone | [Qwen/Qwen3.5-4B](https://huggingface.co/Qwen/Qwen3.5-4B), quantised by [unsloth](https://huggingface.co/unsloth/Qwen3.5-4B-GGUF) | Apache-2.0 |
| Qwen3-Embedding 0.6B, GGUF Q8_0 | Find anything (search) | [Qwen/Qwen3-Embedding-0.6B-GGUF](https://huggingface.co/Qwen/Qwen3-Embedding-0.6B-GGUF) | Apache-2.0 |
| whisper.cpp b5907 (`whisper-bin-x64.zip`) | Voice notes for the phone assistant | [ggml-org/whisper.cpp](https://github.com/ggml-org/whisper.cpp) | MIT |
| Whisper `small` model (`ggml-small.bin`) | Voice notes for the phone assistant | [ggerganov/whisper.cpp](https://huggingface.co/ggerganov/whisper.cpp), from OpenAI's [Whisper](https://github.com/openai/whisper) | MIT |

Tools that Deskbud can install for you through winget (FFmpeg, pandoc, LibreOffice, yt-dlp) are separate programs under their own licenses. Deskbud doesn't include or redistribute them.

The brief's fun facts are English Wikipedia's "Did you know" hooks (CC BY 3.0, by Wikipedia's editors), from the [enwiki-did-you-know](https://huggingface.co/datasets/derenrich/enwiki-did-you-know) dataset.
