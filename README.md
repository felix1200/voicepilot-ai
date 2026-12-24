# VoicePilot AI

VoicePilot AI is a Windows desktop assistant built with Tauri 2, React, TypeScript, and Rust. The current 0.1.0 preview is a **local-first planning and image/OCR assistant**, not yet a full autonomous computer-control agent.

## Download the Windows installer

1. Open the repository's [Actions page](https://github.com/felix1200/voicepilot-ai/actions).
2. Open the latest successful **Windows desktop build** for the current `main` commit.
3. Under **Artifacts**, download `VoicePilot-Windows-Installer`.
4. Extract the ZIP and run the `.exe` installer.

GitHub Actions artifacts currently expire after 14 days. The installer is not code-signed in this preview, so Windows SmartScreen may show an unknown-publisher warning. Only install builds from this repository.

## First-run setup

### 1. Install Ollama

Install Ollama for Windows from [ollama.com](https://ollama.com), then open a terminal and run:

```powershell
ollama pull qwen2.5:3b
ollama pull qwen2.5vl:3b
```

The first model powers local task planning; the vision model powers image understanding. These model downloads are large and are intentionally started by you, not silently by VoicePilot. Start Ollama before opening VoicePilot. The app's model status panel checks the local service and installed model names.

### 2. Use VoicePilot

- **Plan with local AI:** enter a task and choose Plan with local AI. The model returns a draft plan for review; it does not execute it.
- **Save task:** saves the task in the local SQLite history on this PC.
- **Voice input:** uses the Windows WebView/browser speech-recognition provider when available. It is not guaranteed to work offline and may send audio to that provider. Windows voice typing (Win + H) is an alternative.
- **Read text from image:** choose an image or capture a screen/window, then run local OCR. First use downloads Tesseract engine/language data; after caching, OCR runs locally.
- **Understand image:** sends the selected image to the local Ollama vision service at `127.0.0.1:11434`; it is not sent to a VoicePilot cloud service.

## Privacy and safety boundaries

- Task planning and image analysis use the local Ollama service.
- Task history is stored in a local SQLite database.
- Screen capture only starts after you press the capture button and choose a screen/window. The capture stream is stopped after one frame.
- Image/OCR content is treated as untrusted input.
- Shell execution and all operating-system actions are disabled. AI output is never executed as a command.
- This preview does not include Google/Email account sign-in, cloud AI quota, offline Whisper speech recognition, or autonomous mouse/keyboard/app control.

## Troubleshooting

- **Ollama not connected:** open Ollama and click Refresh status in VoicePilot.
- **Model missing:** run the relevant `ollama pull` command above, then refresh.
- **Planning fails:** check that Ollama is running and `qwen2.5:3b` appears in the status panel.
- **Image understanding fails:** check that `qwen2.5vl:3b` is installed.
- **Voice input unavailable:** use Windows voice typing (Win + H) or type the task.
- **OCR first run needs internet:** allow the initial Tesseract data download; subsequent runs can use the cached data.

## Development

Requirements: Node.js 22, Rust stable with the Windows MSVC toolchain, and WebView2.

```powershell
npm install
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
npm run tauri build
```

The GitHub Actions workflow builds the Windows NSIS installer, runs the frontend production build and Rust tests, verifies the installer output, and uploads the installer artifact.


## Web preview (local-only)

The browser build now provides an installable PWA shell with a local task workspace and in-browser OCR. Tasks are stored in the current browser profile only; they do not sync across devices. OCR processes the selected image in the browser. Google/email sign-in, cloud AI, server-side quotas and account sync are not enabled yet. The Web preview does not provide native Windows automation or local desktop model access.

For local browser development, run `npm install` and `npm run dev`. The PWA install experience and service worker require a production build served over HTTPS (or localhost).
