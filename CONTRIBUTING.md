# Contributing

## Workflow

- Keep changes scoped and submit coherent batches rather than many tiny commits.
- Preserve the accepted product scope and security boundaries in `docs/PRODUCT_SPEC.md`.
- Record architecture changes in `docs/architecture/DECISIONS.md` before implementation.
- Add tests for behavior and failure modes; security-sensitive changes require explicit negative tests.
- Never commit secrets, personal data, raw screen captures, or microphone recordings.

## Code quality

- Prefer typed interfaces and small modules with explicit ownership.
- Fail closed on invalid model output or uncertain automation context.
- Avoid retrying non-idempotent desktop actions.
- Update documentation and changelog with user-visible behavior changes.

## Pull requests

Describe intent, affected components, test evidence, privacy/security impact, and rollback considerations.
