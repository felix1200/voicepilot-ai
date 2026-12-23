# Phase 1 — Desktop Foundation

## Scope
A buildable Tauri 2 + React + TypeScript + Rust desktop shell. No speech recognition, model inference, cloud authentication, database persistence, or Windows automation is connected in this phase.

## Implemented baseline
- Vite + React + TypeScript frontend.
- Tauri 2 Rust entry point and minimal core capability.
- Windows NSIS installer target.
- Assistant and activity-history navigation.
- Task composer placeholder with explicit notice that requests are not sent or executed.
- Initial desktop visual system.

## Deliberately disabled
Microphone capture, background listening, OS automation, keyboard hooks, screenshots, OCR, UIA, shell/process execution, network/model calls, account authentication, prompt persistence, auto-update, and code signing.

## Local development prerequisites
Windows 10/11, Node.js LTS, Rust stable with MSVC toolchain, and WebView2 runtime.

Commands: npm install; npm run tauri dev; npm run tauri build.

Configure signing through secure release infrastructure before public distribution. Never commit signing keys.

## Next engineering tasks
1. Run npm install, TypeScript/Vite build, and Tauri Windows build on a Windows runner.
2. Add CI workflow and lockfile.
3. Introduce typed Rust IPC; never expose arbitrary command execution.
4. Add SQLite migrations and redacted structured logging.
5. Add first-run permission explanation and persisted settings.


## Current incremental capabilities
- User-triggered screen/window capture with immediate stream shutdown.
- Local Tesseract OCR for English and Simplified Chinese.
- Optional local image understanding through Ollama `/api/chat` with a vision model (default: `qwen2.5vl:3b`). The user must install the model separately; the app does not silently download model weights.
- Image payloads are restricted to PNG/JPEG/WebP and a 15 MB source-file limit. Images are sent only to the loopback Ollama endpoint.
- Windows CI uploads the generated NSIS installer as a 14-day workflow artifact.
- Image content is treated as untrusted input; visual analysis cannot trigger desktop actions.
