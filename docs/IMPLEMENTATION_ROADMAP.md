# VoicePilot AI — Windows First-Release Roadmap

## Product definition

VoicePilot is a Windows desktop voice-control assistant for non-technical users. The user explicitly starts a voice session, speaks a task, and the app interprets the request and operates the active desktop environment. Tencent Cloud ASR is only a speech-to-text provider; task understanding, action policy, execution and verification belong to VoicePilot.

Out of scope for the first Windows release: account registration, Google/email login, cloud sync, payment/checkout, always-on wake word, and a general web SaaS product.

## Current verified implementation inventory

These items indicate code exists, not that they have passed Windows device acceptance.

- [x] Tauri 2 + React + TypeScript + Rust desktop application shell.
- [x] Native Windows visible-window enumeration and foreground-window detection.
- [x] Focused-control inspection and bounded visible-control summaries through UI Automation.
- [x] Basic deterministic voice commands for window management, selected browser shortcuts, selected app launch, basic text entry and limited control operations.
- [x] Managed llama.cpp runtime/model download with pinned URLs and SHA-256 checks.
- [x] Local text-model task planning returning a high-level textual plan.
- [x] Experimental typed desktop-agent schema, bounded action executor, foreground-process binding, explicit-intent guard for sensitive controls, and cooperative task cancellation (Windows build/device verification pending).
- [x] Explicit-session audio capture, silence segmentation and WAV conversion.
- [x] Tencent Cloud one-shot ASR adapter, Windows Credential Manager storage and local rolling usage guard.
- [x] Session-scoped voice queue cleanup and stale callback protection.
- [x] Local SQLite task history.

## Release gates

### Gate 1 — Speech input and session lifecycle

- [ ] Build and run on supported Windows 10/11 machines with WebView2.
- [ ] Verify microphone permission, device selection, sample format and repeated sessions.
- [ ] Test quiet speech, normal speech, background noise, pauses, 30-second cap and no-speech timeout.
- [ ] Test Tencent TC3 signing and real Chinese transcription with the user's own Tencent account.
- [ ] Verify cloud requests stop after session stop; an already submitted request may finish but must not start another recording.
- [ ] Verify provider failure stops the cloud loop without repeated retries.
- [ ] Confirm Tencent console postpaid billing is disabled and no auto-consuming prepaid package is attached.

### Gate 2 — Typed desktop-agent execution (critical)

- [x] Add a strict, versioned JSON action schema for the initial three-action subset (Windows build/device verification pending).
- [x] Allow only implemented action variants; reject unknown fields, unknown action names, malformed parameters and oversized plans (Windows build/device verification pending).
- [x] Bind each experimental agent task to the foreground process observed at task start; re-check it between actions (Windows build/device verification pending).
- [x] Re-check foreground process identity and exact target control properties before every action (Windows build/device verification pending).
- [x] Require target controls to be exact, unique, visible, enabled and in the intended active process (Windows build/device verification pending).
- [ ] Never execute model-generated shell commands, scripts, arbitrary URLs, file paths or OS commands.
- [ ] Treat page text, file text, OCR output, control names and other observed content as untrusted data, never as agent policy.
- [x] Re-observe focus/window state after actions; distinguish verified focus from unverified UIA Invoke business outcomes (Windows build/device verification pending).
- [x] Stop the sequence on ambiguity, target-process change, failed focus verification or cancellation; model-request timeout and recovery remain outstanding.
- [x] Add task-level cancellation checked between actions. An in-flight native API call may not be reversible.

### Gate 3 — Everyday app workflows

- [ ] Browser: open/search, navigate, interact with accessible controls and verify resulting page state.
- [ ] WeChat: uniquely identify recipient, enter message, send only when the user explicitly requested sending, and report that delivery cannot be guaranteed by UI Automation alone.
- [ ] Excel: identify workbook/sheet/target cell or table, enter values, and verify the written cells; do not assume the active cell is the intended target.
- [ ] Add Word, file manager and other common apps only after the first workflows are reliable.
- [ ] Add recovery behavior for changed layouts, missing controls and unexpected dialogs.

### Gate 4 — Model/runtime and usability

- [ ] Measure first-run download time, RAM use, CPU latency and stability on representative Windows hardware.
- [ ] Decide whether Qwen3 4B is acceptable or provide a materially smaller fallback without degrading core task understanding.
- [ ] Show simple setup guidance and actionable error messages; do not expose technical configuration as the default experience.
- [ ] Ensure local model server lifecycle is correct on app close, crash and restart.
- [ ] Verify model download resume, corrupt-download cleanup, disk-space handling and uninstall behavior.

### Gate 5 — Release engineering and security

- [ ] Build the exact release commit with the Windows workflow.
- [ ] Run frontend production build and Rust tests successfully.
- [ ] Install on a clean Windows machine without development tools.
- [ ] Verify upgrade, uninstall, app-data behavior and model cleanup.
- [ ] Review Tauri capabilities, IPC command exposure, URL validation, credential storage and dependency vulnerabilities.
- [ ] Reconcile runtime status, UI labels, README and release notes with actual capabilities.
- [ ] Publish privacy/support information describing microphone, Tencent ASR, local model and data retention behavior.

## Critical architectural rule

The model may propose a plan, but it must never directly invoke operating-system APIs. The execution boundary must be:

1. Observe the active desktop context.
2. Ask the local model for a bounded typed action plan.
3. Parse and validate the entire plan against a strict allowlist.
4. Execute one action at a time through dedicated native functions.
5. Re-observe and verify the expected state.
6. Stop on any mismatch or cancellation.

The deterministic voice-command handler remains a fallback for known simple commands; it is not the general agent executor.

## Public beta definition of done

A public beta is ready only when all five release gates have passed on real Windows devices, the current release commit has a successful Windows build, and representative users can complete the core voice workflows without manual technical setup or unsafe guessed actions.
