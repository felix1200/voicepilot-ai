# VoicePilot AI — Product Architecture

## Product direction

VoicePilot AI is a dual-surface AI desktop agent:
- **Web app / PWA:** acquisition, account access, cloud AI, task workspace, usage visibility, help and product updates.
- **Windows desktop app:** local inference, local files and screen context, offline-capable workflows, and explicitly approved desktop actions in a later phase.

Both clients share one identity, entitlement and usage contract. The first release remains an assistant that plans and helps; it must not be described as an unrestricted autonomous computer operator.

## Architecture boundaries

1. React UI talks to typed application services, never directly to provider SDKs or secrets.
2. A platform adapter separates browser capabilities from Tauri/Rust capabilities.
3. An AI router selects local inference when available and permitted; cloud inference is an explicit fallback/choice subject to account entitlement and remaining quota.
4. Server APIs own identity verification, quota accounting, provider credentials, entitlement decisions, and audit events.
5. Desktop-only capabilities (filesystem, native window/screen access, OS automation) are unavailable to the web client unless a browser API explicitly grants a narrower permission.

## Platform capability matrix

| Capability | Web/PWA | Windows desktop |
|---|---|---|
| Google + email sign-in | Planned | Planned, shared identity |
| Cloud AI | Yes, after backend and quota controls | Yes, after backend and quota controls |
| Local model | Browser capability is optional/not guaranteed | Primary local inference target |
| Task history | Account-scoped server sync | Local-first with optional account sync |
| File access | User-selected files only | User-approved file access |
| Screen context | Browser screen picker, explicit per-session permission | Explicit user-initiated capture |
| OS keyboard/mouse/app control | No general OS control | Later phase, allowlisted and approval-gated |
| Payments | Disabled initially | Disabled initially |

## AI routing contract

Define a provider-neutral request containing task type, text, optional user-selected attachments, privacy choice, preferred execution mode, and request ID. The router returns provider, model, output, token/latency metadata, and a safe error category. Never expose provider API keys to clients.

Routing policy:
- Prefer local inference for supported desktop tasks when the local engine is ready.
- If local inference is unavailable, offer cloud execution only when the user has chosen/consented and server-side quota is available.
- Do not silently upload local files, screen captures, or images to cloud providers.
- Cloud requests must be size-limited, authenticated, rate-limited, and logged without storing sensitive payloads by default.
- Provider failure must not trigger an unbounded retry or silently switch to a more expensive model.

## Security model

- Treat all model output, OCR, screenshots, files and web content as untrusted data.
- No direct shell execution, arbitrary code execution, or arbitrary URL opening from model output.
- Future desktop actions must use typed, allowlisted actions, preview the exact action, require user approval, and log the result.
- Sensitive actions require a fresh confirmation. Destructive or financial actions remain out of scope until separately designed.
- Keep provider credentials and signing keys in server/release secrets, never in source control or client bundles.
- Enforce per-user data isolation on every server query and object-storage operation.

## Current implementation truth

The current repository is a Tauri desktop preview with React UI, Rust commands, local SQLite, Tesseract OCR, screen capture and optional Ollama integration. It does **not** yet contain the production web SaaS, shared authentication, cloud quota backend, payment processing, llama.cpp runtime, or approved OS automation. CI success is not equivalent to real-device acceptance.
