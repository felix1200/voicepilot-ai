# VoicePilot AI

Windows desktop AI agent controlled by voice and natural language.

> Product name is provisional. This repository is the single source of truth for the VoicePilot AI product.

## Product decisions

- Windows 10/11 first; macOS and Linux are out of scope for the MVP.
- Core product: a desktop AI agent that can understand requests, plan tasks, and safely operate supported desktop applications. Basic voice commands are included, but this is not merely a voice-command utility.
- Local models: unlimited use in the free tier, subject to the user's hardware and local model availability.
- Cloud models: sign-in required and usage governed by a limited free quota.
- Initial authentication: Google and email.
- Launch is free; no live payment collection at launch. Subscription, entitlement, usage ledger, order, and payment interfaces must be designed in from the beginning.
- Models never execute arbitrary shell commands directly. All actions pass through a local policy and execution layer.
- No continuous screen recording. UI Automation, OCR, and screenshots are used only when needed and under user controls.

## Documentation

- `docs/PRODUCT_SPEC.md` — approved product and MVP baseline.
- `docs/architecture/DECISIONS.md` — architecture decisions and open ADRs.
- `docs/architecture/SYSTEM_OVERVIEW.md` — system boundaries and runtime flow.
- `docs/API_CONTRACT.md` — initial API contract.
- `docs/DATA_MODEL.md` — initial persistence model.
- `docs/ROADMAP.md` — phased delivery and acceptance gates.
- `SECURITY.md` — security principles and reporting.
- `CONTRIBUTING.md` — engineering workflow.

## Status

Phase 0 — repository and engineering baseline. No production credentials or secrets belong in this repository.
