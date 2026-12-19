# tutoX

**Turn tutorial videos into working code — privately, on your own computer.**

tutoX is a small desktop app for people who learn by watching coding tutorials. Paste a YouTube link or pick a video file, and tutoX finds the moments where code appears on screen, reads it with OCR and a local vision model, and gives you one clean code result. No account, no uploads, no cloud API — the video and the extracted code stay on your machine.

**チュートリアル動画から、コードを取り出す。**

tutoX は、コーディング動画を見ながら学ぶ人のための小さなデスクトップアプリです。YouTube のリンクを貼るか、手元の動画ファイルを選ぶだけで、コードが映っている場面を自動で見つけ、OCR とローカルの画像認識モデルで読み取り、ひとつのコードとしてまとめます。アカウント登録もクラウドへのアップロードもありません。動画も抽出したコードも、あなたの PC の中だけで扱います。

Tauri v2 desktop app (Rust backend, React + TypeScript frontend).

## Two input modes, one pipeline

| Mode | What happens |
| --- | --- |
| **YouTube URL** | Validate the URL → `yt-dlp -J` for title, duration, formats, thumbnail → stream the video into `ffmpeg` via stdin and extract frames (no full file written). If streaming is not permitted/available, fall back to a full `yt-dlp` download in a temp folder that is deleted afterwards. |
| **Local video** | Pick or drop an MP4 / MKV / MOV / WebM → `ffprobe` reads metadata and a poster frame → `ffmpeg` extracts frames on-device. |

Both paths produce the same `VideoSource` value, which is the only thing the OCR / LLM pipeline sees.

```jsonc
// VideoSource (src-tauri/src/video/source.rs)
{
  "id": "youtube-9f1c…",
  "origin": { "kind": "youtube", "url": "https://…", "video_id": "dQw4w9WgXcQ" },
  // or: { "kind": "local", "path": "/home/me/recordings/demo.mp4" }
  "title": "Build a REST API in 10 minutes",
  "duration_secs": 612.0,
  "width": 1920, "height": 1080, "fps": 30.0, "codec": "h264",
  "filesize_bytes": 48234496,
  "thumbnail": "https://… or /tmp/tutox/thumbs/local-….jpg",
  "formats": [{ "format_id": "137", "label": "1080p · mp4", "ext": "mp4", "height": 1080, "fps": 30, "filesize": null }]
}
```

## Requirements

| Tool | Needed for | Notes |
| --- | --- | --- |
| Rust (stable) + Node 20+ | Building the app | Tauri v2 prerequisites for your OS |
| `ffmpeg` + `ffprobe` | Frame extraction, local metadata | Required |
| `yt-dlp` | YouTube import | Required for YouTube links; nightly builds supported |
| `tesseract` | OCR stage | Optional; skipped with a warning when missing |
| [Ollama](https://ollama.com) with a vision model | Local LLM stage | Required for AI code extraction; defaults to `http://127.0.0.1:11434`, model `qwen2.5vl:7b` |

The setup panel can install missing tools, and optional stages (OCR, LLM) are
skipped with a warning when their tool is absent.

## First-time setup

On first launch, if anything is missing, tutoX opens a setup checklist:

- **FFmpeg** — downloads the latest stable static build (ffmpeg + ffprobe) and installs it into tutoX's managed folder.
- **yt-dlp** — downloads the latest nightly build from `yt-dlp/yt-dlp-nightly-builds`.
- **Tesseract** — installs through the system package manager (`dnf`, `apt-get`, `pacman`, `zypper`, `apk`, Homebrew or winget) with `pkexec`/`sudo` when needed.
- **Ollama** — installs the official release into tutoX's folder, starts the local server, and lets you pick a vision model (`qwen2.5vl:7b`, `qwen2.5vl:3b`, `gemma3:4b`, `llama3.2-vision:11b`, `llava:7b`, `moondream`, or a custom tag) and pull it in-app with live progress.

Every step also has an "open download page" button for GitHub / official pages. Progress is streamed over `setup://progress`. Installed tools live in `~/.local/share/tutox/bin` on Linux (`%LOCALAPPDATA%\tutox\bin` on Windows, `~/Library/Application Support/tutox/bin` on macOS) and are picked up without restarting. The chosen model is saved in `settings.json` there. Closing the checklist remembers the choice; the header **Setup** button (with a missing-count badge) reopens it anytime.

Environment variables:

- `TUTOX_YTDLP` — explicit path to the `yt-dlp` binary
- `TUTOX_OLLAMA_URL` — Ollama base URL (default `http://127.0.0.1:11434`)
- `TUTOX_OLLAMA_MODEL` — overrides the vision model picked in setup
- `TUTOX_DATA_DIR` — overrides tutoX's managed data folder (tools + settings)

## Run

```bash
./run.sh               # rebuild frontend + backend and launch
npm install
npm run tauri dev      # desktop app
npm run tauri build    # bundle
```

Backend tests and checks:

```bash
cd src-tauri
cargo test
cargo clippy --all-targets
```

## Module structure

```
src-tauri/src/
├── main.rs
├── lib.rs                 # Tauri builder + command registration
├── error.rs               # serializable AppError
├── setup.rs               # tool installers, Ollama pull, saved model, link allowlist
├── util.rs                # data dir, binary lookup (managed bin first), temp paths, ids
├── commands/
│   ├── video_url.rs       # probe_video_url
│   ├── local_video.rs     # probe_local_video, extract_frames
│   ├── video_info.rs      # capabilities
│   ├── setup.rs           # install_tool, start_ollama, set/pull_ollama_model, open_external
│   └── pipeline.rs        # run_pipeline
├── video/
│   ├── source.rs          # shared VideoSource / SourceOrigin
│   ├── metadata.rs        # ffprobe + yt-dlp metadata → VideoSource
│   ├── downloader.rs      # yt-dlp wrapper + YouTube URL parsing
│   ├── frame_extractor.rs # ffmpeg sampling, stream + download fallback
│   └── frame_detector.rs  # dHash + near-duplicate filtering
└── processing/
    ├── ocr.rs             # Tesseract CLI
    ├── llm.rs             # Ollama vision client
    ├── code_merger.rs     # parse/dedupe fenced code blocks, notes
    └── pipeline.rs        # orchestrates stages, emits progress events
```

### Pipeline details

1. **Frame sampling** — `ffmpeg` produces candidate JPEGs at a fixed interval plus 9×8 grayscale thumbnails in the same pass. For long videos the interval is raised automatically so at most 600 candidates are decoded.
2. **Frame detection** — each candidate gets a 64-bit difference hash; frames within `dedupe_distance` of the last kept frame are discarded. Duplicate JPEGs are removed from disk.
3. **OCR** — `tesseract <frame> stdout --psm 6` when installed.
4. **Local LLM** — each frame is sent to Ollama (`/api/generate` with the image base64-encoded) with a prompt asking for a one-line description and an exact transcription of any visible code in a fenced block.
5. **Code output** — fenced blocks are parsed, normalized, de-duplicated across frames (with an occurrence count) and emitted as Markdown; description lines become walkthrough notes.

Progress is streamed to the UI through the `pipeline://progress` event.

### Frontend

- `src/App.tsx` — shell, empty state, tutorial list and analysis orchestration
- `src/components/AddSourceDialog.tsx` — "Add tutorial video" dialog with the two tabs (YouTube URL / Local video), validation, paste, native drag & drop and metadata preview
- `src/components/SourceDetail.tsx` — source header, sampling density, progress
- `src/components/AnalysisPanel.tsx` — frame grid with descriptions/OCR and the extracted code panel
- `src/components/InfoPanel.tsx` — about panel opened from the bottom-left info button, with a shortcut to setup
- `src/components/SetupPanel.tsx` — first-run onboarding checklist and ongoing setup dialog with live progress, model picker and download links
- `src/types.ts` — shared TypeScript types (sources, capabilities, setup progress)
- `src/components/Icon.tsx` + `src/components/icons.ts` — inline Material Symbols Rounded icons
- `src/assets/logo.svg` — app logo (Material Symbols `smart_display`, filled)
- `src/api.ts` — typed wrappers around the Tauri commands and asset URLs

Icons and the logo are fetched from [google/material-design-icons](https://github.com/google/material-design-icons) (Apache-2.0) and bundled locally, so they render offline.

## Permissions & access notes

Metadata retrieval, frame streaming and full downloading are separate capabilities. yt-dlp cannot guarantee arbitrary per-frame access for every YouTube URL; when streaming is not available the app tries a normal download. Only process content you are permitted to access, and respect YouTube's Terms of Service and the rights of content owners.
