# VoicePilot AI

Windows desktop AI agent controlled by voice and natural language.

## Product baseline

- Windows 10/11 first. macOS/Linux are out of MVP scope.
- Core product: an AI desktop agent that understands requests, plans tasks, and safely operates supported desktop applications. Basic voice commands are included.
- Free tier: unlimited local-model usage, constrained by the user's hardware and local model availability; limited cloud-model quota.
- Initial sign-in: Google and email.
- Launch is free. No live payment collection at launch, but plans, entitlements, usage ledger, orders, subscriptions, and payment-provider interfaces are designed from day one.
- Models cannot directly execute arbitrary shell commands. Every action passes through a local policy and execution layer.
- No continuous screen recording. UI Automation, OCR, and screenshots are used only when needed and under user controls.

## Documentation

- [Product specification](docs/PRODUCT_SPEC.md)
- [System overview](docs/architecture/SYSTEM_OVERVIEW.md)
- [Architecture decisions](docs/architecture/DECISIONS.md)
- [API contract](docs/API_CONTRACT.md)
- [Data model](docs/DATA_MODEL.md)
- [Roadmap](docs/ROADMAP.md)
- [Security](SECURITY.md)
- [Contributing](CONTRIBUTING.md)

Phase 0 engineering baseline. Never commit credentials, tokens, signing keys, or user data.
