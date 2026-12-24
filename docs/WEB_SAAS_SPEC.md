# VoicePilot AI — Web SaaS and PWA Specification

## Goal

Provide a useful browser-based VoicePilot experience without pretending that browser permissions equal native desktop access. The web client is also the primary onboarding and acquisition surface.

## Planned routes

- `/`: product landing page, concise value proposition, feature comparison, privacy/security explanation, FAQ and install/download links.
- `/app`: authenticated assistant workspace.
- `/tasks`: account-scoped task history.
- `/settings`: profile, connected login methods, privacy controls, export/delete account entry points.
- `/usage`: current free allowance and reset information.
- `/legal/privacy`, `/legal/terms`: privacy and terms.
- Payment/checkout routes are not exposed while payments are disabled.

## Web MVP

1. Responsive React application deployable to Vercel.
2. Google and email authentication using a server-verified identity provider.
3. Text task planning through the server-side AI gateway.
4. Account-scoped task history.
5. Clear quota balance and transparent quota errors.
6. Optional user-selected image/file input only after privacy and upload limits are implemented.
7. PWA manifest, icons, service worker strategy, HTTPS and install guidance.

## Explicit web limitations

- No arbitrary access to local filesystem; users choose files through browser controls.
- Screen sharing/capture requires a secure context and explicit browser permission. Permission is session-scoped and may be unavailable in some browsers.
- No general OS mouse/keyboard control.
- Speech recognition depends on browser/device support and must be presented as optional, not guaranteed offline.
- The web app must not claim that local desktop-only models or capabilities are available in every browser.

## Shared account contract

The client receives only a minimal session profile, entitlement summary, usage balance and feature flags. The server remains authoritative. Never trust a client-provided user ID, plan name, quota amount or payment state.

## Deployment

- Host the web client on Vercel with production and preview environments.
- Keep secrets in server-only environment variables.
- Configure a custom domain, HTTPS, security headers, CSP, error monitoring and privacy-conscious analytics before public launch.
- Use feature flags to keep incomplete cloud features and payment routes unavailable.
- Verify desktop build remains independent: Tauri-only APIs must be behind platform adapters and must not be imported by web-only modules.

## Acceptance criteria

- A new user can visit the landing page and understand web vs desktop capabilities.
- Sign-in and sign-out work with Google and email, with verified callback handling.
- User A cannot read or mutate User B's tasks.
- Quota is checked and decremented server-side, not in browser state.
- Refreshing or opening a second device does not create a second entitlement balance.
- Web build contains no provider secret, payment secret, or desktop-only command dependency.
- Payment UI and checkout routes remain disabled until an explicit launch decision.
