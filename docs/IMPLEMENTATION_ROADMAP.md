# VoicePilot AI — Implementation Roadmap

## Phase 0 — Foundation and product boundaries

- [x] Confirm dual Web + Windows desktop direction.
- [x] Confirm Google + email as initial account methods.
- [x] Confirm payment interfaces may be reserved but all payment functionality stays disabled.
- [x] Record local-first + limited cloud allowance direction.
- [x] Windows installer CI produces an artifact.
- [ ] Perform clean-machine Windows installation and feature verification.

## Phase 1 — Architecture refactor

- [x] Introduce a typed platform capability boundary and desktop invoke guard (full UI migration remains outstanding).
- [ ] Move all Tauri IPC calls out of the desktop UI into dedicated feature adapters.
- [x] Add browser capability detection and explicit desktop-only capability rejection.
- [ ] Add provider-neutral AI request/response contracts.
- [ ] Add structured, privacy-safe error handling.
- [ ] Preserve all existing desktop behavior during refactor.

## Phase 2 — Managed local AI

- [ ] Prototype llama.cpp runtime as a Tauri-managed sidecar.
- [ ] Benchmark Qwen3 4B Q4_K_M and lower-memory fallback.
- [ ] Evaluate a distinct vision model.
- [ ] Implement transparent model download, resume and SHA-256 verification.
- [ ] Test CPU/RAM profiles, restart, corruption recovery and uninstall.
- [ ] Remove Ollama user prerequisite only after real-device release gate passes.

## Phase 3 — Web SaaS MVP

- [x] Build responsive browser workspace/PWA shell (local-only preview; no account/cloud sync yet).\n- [ ] Build landing page and responsive authenticated workspace.
- [ ] Implement Google + email sign-in and secure sessions.
- [ ] Add account-scoped tasks and settings.
- [ ] Add server-side cloud AI gateway and provider secret isolation.
- [ ] Implement server-side quota reservation, usage ledger and idempotency.
- [ ] Add privacy controls, rate limits and observability.
- [ ] Deploy web client and API to production with preview environments.
- [x] Add PWA manifest, install metadata, service-worker cache and offline navigation fallback.\n- [ ] Verify installability and offline behavior in Chrome/Edge on real devices.\n- [x] Add local task JSON export/import with validation (browser profile only).

## Phase 4 — Shared identity and entitlements

- [ ] Define stable internal account IDs independent of OAuth provider.
- [ ] Support multiple login methods linked safely to one account.
- [ ] Share entitlement and usage contracts across Web and desktop.
- [ ] Add account data export and deletion workflows (local task backup exists; account export/deletion awaits auth backend).
- [ ] Test cross-device consistency and tenant isolation.

## Phase 5 — Monetization readiness (still disabled)

- [x] Specify provider-neutral billing contracts and disabled no-op adapter behavior (implementation remains pending).
- [ ] Add feature flags and server-side kill switch.
- [ ] Select provider only after traffic and business validation.
- [ ] Complete legal and operational payment checklist.
- [ ] Enable checkout only after explicit owner authorization.

## Phase 6 — Approved desktop automation

- [ ] Define typed allowlisted actions and risk tiers.
- [ ] Show exact action preview and require user approval.
- [ ] Add cancellation, timeout, audit trail and safe rollback where possible.
- [ ] Keep arbitrary shell execution and unreviewed model-generated commands prohibited.

## Definition of done for public beta

- Clean Windows install and core desktop tests pass.
- Web sign-in, task isolation and cloud quota tests pass.
- Local/cloud routing is transparent and privacy choices are explicit.
- No secrets in client bundle or repository.
- Payments remain unavailable unless separately approved.
- Privacy, terms, support, account deletion and incident response are ready.


## Phase 7 — Desktop awareness foundation

- [x] Add native Windows enumeration of visible application windows and foreground-window detection.
- [x] Expose a typed native command for inspecting open windows.
- [x] Allow a natural-language voice request to summarize the active window and other visible windows.
- [x] Add focused-control inspection and bounded visible-control summaries through Windows UI Automation.
- [ ] Expand safe element targeting and post-action verification across more control types; current checkbox, dropdown and edit focus checks are partial, while Invoke controls do not prove business success.
- [ ] Add browser DOM/accessibility integration and Excel application APIs.
- [ ] Add recovery, cancellation, and action-specific confirmation flows.

## Phase 8 — High-accuracy voice input (Tencent Cloud ASR, free-only)

- [x] Record provider-neutral, quality-first and free-only product decision.
- [ ] Build a repeatable Chinese ASR benchmark set and scoring harness.
- [x] Add explicit-session browser audio capture and conversion to 16 kHz mono PCM16 WAV.
- [x] Add native WAV format/size/duration validation with unit tests.
- [x] Select Tencent Cloud ASR as the initial provider; use the one-shot SentenceRecognition API for the first implementation.
- [x] Skip a three-vendor benchmark to reduce selection and implementation time; keep the provider boundary replaceable.
- [x] Add Tencent Cloud one-shot ASR adapter using Tencent API v3 signing; keep credentials out of the client bundle.
- [x] Store provider credentials in Windows Credential Manager (never plaintext config or source code).
- [x] Add a Tencent ASR settings section and continuous session loop with silence-triggered, session-scoped capture.
- [x] Enforce a conservative rolling 30-day local cap of 4 hours and fail closed before requests.
- [x] Stop active microphone capture immediately when the user stops the voice session (an already submitted HTTP request cannot be recalled).
- [ ] Verify Chinese names, app names, punctuation, mixed Chinese-English and multi-step command transcription on a real Windows device.
- [ ] Keep task understanding, action policy, execution and verification independent from the ASR vendor.
