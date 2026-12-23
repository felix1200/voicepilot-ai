# VoicePilot AI — release verification

## Automated checks (GitHub Actions)
- [ ] Frontend TypeScript + Vite production build succeeds.
- [ ] Rust unit tests pass, including action policy, image payload validation, and Ollama model readiness.
- [ ] Windows Tauri NSIS packaging succeeds.
- [ ] Installer exists and is larger than 1 MB.
- [ ] Installer artifact is uploaded.

## Manual Windows checks (must be run on a real Windows device)
- [ ] Install and launch the NSIS installer.
- [ ] Confirm app window opens and local SQLite history persists after restart.
- [ ] Install/start Ollama; verify model status for qwen2.5:3b and qwen2.5vl:3b.
- [ ] Generate a simple plan and verify no OS action occurs.
- [ ] Capture a selected window/screen and verify capture ends after one frame.
- [ ] Run English and Simplified Chinese OCR on sample images.
- [ ] Run vision analysis with qwen2.5vl:3b.
- [ ] Test microphone permissions and speech provider availability; verify text is editable before planning.
- [ ] Confirm shell command proposals remain non-executable.

## Explicitly not represented as complete in 0.1.0
- Google/Email authentication and cloud account/usage system.
- Offline Whisper speech recognition.
- Approved desktop automation and UI control.
- Code signing and auto-update.
