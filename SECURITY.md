# Security Policy

## Core rules

- Treat all model outputs and external content as untrusted.
- The model cannot invoke arbitrary shell, PowerShell, scripts, or unrestricted process execution.
- The local policy engine is the authorization boundary and rechecks every action immediately before execution.
- Apply least privilege; expose typed automation operations only.
- Require explicit confirmation for consequential actions and never let prompt text waive policy.
- Provide an always-available emergency stop.
- No continuous screen capture or hidden keylogging.
- Redact tokens, credentials, personal content, and screen-derived text from logs and telemetry.

## Reporting

Please do not publish exploitable vulnerabilities or sensitive user data in public issues. Use GitHub private vulnerability reporting when enabled, or contact the project maintainer through the repository owner's verified contact channel.

## Release security

Distribute signed installers and signed update metadata. Verify signatures before installation. Keep dependencies updated and scan build artifacts before release.
