# VoicePilot AI — Implementation Roadmap

## Phase 0 — Foundation and product boundaries

- [x] Confirm dual Web + Windows desktop direction.
- [x] Confirm Google + email as initial account methods.
- [x] Confirm payment interfaces may be reserved but all payment functionality stays disabled.
- [x] Record local-first + limited cloud allowance direction.
- [x] Windows installer CI produces an artifact.
- [ ] Perform clean-machine Windows installation and feature verification.

## Phase 1 — Architecture refactor

- [ ] Introduce typed platform service interfaces.
- [ ] Move Tauri IPC calls out of shared React UI into desktop adapters.
- [ ] Add web adapter with explicit unsupported-capability results.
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
- [ ] Add PWA manifest/install support and verify browser limitations.

## Phase 4 — Shared identity and entitlements

- [ ] Define stable internal account IDs independent of OAuth provider.
- [ ] Support multiple login methods linked safely to one account.
- [ ] Share entitlement and usage contracts across Web and desktop.
- [ ] Add account data export and deletion workflows.
- [ ] Test cross-device consistency and tenant isolation.

## Phase 5 — Monetization readiness (still disabled)

- [ ] Implement provider-neutral billing contracts and disabled no-op adapter.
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
