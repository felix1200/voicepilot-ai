# Delivery Roadmap

## Phase 0 — Engineering baseline
- [x] Create isolated GitHub repository.
- [x] Record approved product decisions and MVP boundaries.
- [x] Define system boundaries, API contract, data model, and ADR backlog.
- [ ] Select backend hosting/database/region and resolve required ADRs.
- [ ] Confirm repository CI, branch protection, license, and release policy.

## Phase 1 — Desktop foundation
- Tauri 2 + React + TypeScript + Rust workspace.
- App shell, tray, settings, first-run onboarding, logging/redaction.
- Local SQLite migrations and typed IPC.
- Windows packaging pipeline and test harness.

## Phase 2 — Agent and safe automation
- Text input and push-to-talk.
- ASR/model provider interfaces and structured task plans.
- Policy engine, risk levels R0–R3, confirmations, stop control.
- Windows UI Automation adapter and deterministic verification.
- OCR/screenshot fallback with explicit permission.

## Phase 3 — Accounts and cloud quota
- Google + email authentication.
- Device registration and revocation.
- Entitlements, quota reservation/settlement, append-only usage ledger.
- Offline/local path remains available without cloud account.

## Phase 4 — Hardening and public MVP
- Security review and prompt-injection tests.
- Supported-app automation test matrix.
- Performance, recovery, install/upgrade/uninstall tests.
- Privacy/legal pages, signed installer and update channel.
- Release notes, support process, incident and rollback runbooks.

## Release gates

No public release until critical/high security findings are closed, cloud quota is server-enforced, risky operations are confirmation-gated, emergency stop is verified, and installer/update signatures are validated.
