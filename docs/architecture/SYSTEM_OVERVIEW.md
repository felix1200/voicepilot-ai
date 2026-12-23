# System Overview

## Architectural principles

1. Separate user interface, agent orchestration, model providers, policy, and operating-system automation.
2. Treat model output, webpages, documents, clipboard content, and UI text as untrusted data.
3. The model proposes structured actions; deterministic local code authorizes and executes them.
4. Keep local inference and local automation usable when cloud services are unavailable.
5. Minimize collected screen/audio data and expose explicit controls.

## Proposed MVP stack

- Desktop shell: Tauri 2.
- UI: React + TypeScript.
- Trusted desktop core: Rust.
- Windows automation adapter: a narrowly scoped Windows UI Automation bridge (implementation language to be confirmed in an ADR; C#/.NET is the initial candidate).
- Local model adapter: Ollama-compatible HTTP API.
- Cloud API: versioned HTTPS JSON API; backend framework/provider to be selected before implementation.
- Persistence: SQLite locally for settings, task history, and audit events; PostgreSQL server-side for accounts, entitlements, and usage ledger.
- Authentication: Google OAuth plus email sign-in; provider implementation to be selected in ADR.
- Packaging: Windows installer with signed binaries and signed update metadata.

## Runtime flow

```text
User (voice/text)
    -> Desktop UI / audio capture
    -> ASR adapter (voice only)
    -> Intent + task planner (local or cloud model)
    -> Strict schema validation
    -> Local policy engine (permissions, risk, allow/deny, confirmation)
    -> Windows automation adapter
    -> Outcome verification
    -> UI result + local audit history
                 |
                 +-> Cloud API for auth, quota reservation/settlement, sync
```

## Trust boundaries

- Model provider: untrusted; may be local or remote.
- Cloud API: authenticated service boundary; never receives unnecessary screen/audio content.
- Desktop core: trusted enforcement point for local action permissions.
- Automation adapter: privileged boundary; expose only typed operations, not a general command runner.
- Update channel: verify signatures before applying updates.

## Action execution contract

Each planned action includes:
- `action_id`, `type`, `target_app`, validated `parameters`.
- `risk_level` (R0–R3), rationale, and whether explicit confirmation is required.
- timeout, cancellation behavior, and postcondition/verification strategy.

The policy engine revalidates immediately before execution. Plans are not blanket authorization: approval is scoped to the displayed plan and expires when material context changes.

## Failure handling

- Fail closed on invalid schema, unknown action type, missing permission, policy error, or uncertain target context.
- Use timeouts and cancellation tokens for inference and automation.
- Retry only operations known to be idempotent or proven not to have executed.
- On partial failure, stop dependent steps and report exact partial state.
