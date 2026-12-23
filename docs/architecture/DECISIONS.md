# Architecture Decisions and ADR Backlog

This file records current decisions. Open items must be resolved in a short ADR before the affected implementation is locked.

## Accepted decisions

| ID | Decision | Rationale |
|---|---|---|
| D-001 | Windows 10/11 first | Focus MVP and automation compatibility |
| D-002 | Tauri 2 + React + TypeScript + Rust core | Desktop distribution with a small trusted native core |
| D-003 | UI Automation before OCR/screenshot | Structured access and data minimization |
| D-004 | Model proposes; local policy authorizes | Prevent arbitrary model-driven system actions |
| D-005 | Local and cloud model provider adapters | Offline capability and provider flexibility |
| D-006 | Local-model use is unlimited in free tier | Subject to hardware/runtime limits |
| D-007 | Cloud usage requires account and limited quota | Cost governance and account-level usage tracking |
| D-008 | Google + email sign-in at launch | Agreed initial authentication scope |
| D-009 | No live checkout at launch; billing domain reserved | Avoid premature payment operations while preserving monetization path |
| D-010 | No continuous screen recording | Privacy-by-default |

## ADRs required before implementation lock

- ADR-001: Email authentication method (magic link, OTP, or password) and account-linking behavior.
- ADR-002: Backend hosting, database provider, deployment region, backups, and data residency.
- ADR-003: ASR choices for local/offline and cloud transcription; latency, language coverage, licensing, and cost.
- ADR-004: Windows UI Automation bridge language/runtime and safe IPC protocol.
- ADR-005: Initial cloud quota units, allowance, reset period, and cost ceilings. Product config must be changeable without client release.
- ADR-006: Minimum Windows build supported and packaging/update/signing provider.
- ADR-007: Local model discovery, download UX, model license notices, and hardware compatibility policy.
- ADR-008: Privacy retention defaults, telemetry opt-in, and account deletion workflow.

## Change process

For each ADR record: context, options considered, decision, consequences, security/privacy impact, and date. Do not silently change accepted product decisions.
