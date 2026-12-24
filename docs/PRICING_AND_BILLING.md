# VoicePilot AI — Entitlements, Usage and Deferred Payments

## Launch decision

**Payments are reserved architecturally but disabled at launch.** Do not connect a payment processor, create real checkout sessions, expose purchase buttons, collect card data, or accept payments until the product owner explicitly authorizes monetization after traffic validation.

## Initial launch mode

- Free access only.
- Local model usage: intended to be unlimited, subject to device capacity and fair-use safeguards.
- Cloud AI: limited free allowance, with the exact allowance set after model cost and abuse testing.
- Account required for cloud quota; local-only desktop features may remain usable without an account if privacy and product policy allow.
- No paid tiers are visible or purchasable during this phase.

## Future commercial model (not active)

Possible future tiers for testing only:
- Free: $0.
- Plus: indicative $4.99/month.
- Pro: indicative $9.99/month.

These are planning placeholders, not published prices or commitments. Define exact quotas, model access and usage caps only after measuring real cost per active user, retention and conversion.

## Provider-neutral billing boundary

Create interfaces and data contracts without integrating a payment provider:
- `BillingProvider`: future adapter for checkout, customer portal, subscription cancellation and refund operations.
- `EntitlementService`: authoritative feature/plan access checks.
- `UsageLedger`: append-only usage and adjustment events.
- `WebhookVerifier`: provider-specific signature and replay verification, implemented only when a provider is selected.

A no-op billing adapter must report `payments_enabled=false` and reject all checkout, purchase, subscription and refund mutations. It must not simulate successful payment.

## Suggested data model

- `accounts`: internal account ID and identity-provider subject mapping.
- `entitlements`: account, plan key, feature flags, status, effective dates and source.
- `usage_ledger`: immutable usage/adjustment entries with request ID, units, model, reason and timestamp.
- `usage_balances`: optional cached balance, reconciled from ledger.
- `billing_customers`: future external customer mapping; empty until provider integration.
- `billing_events`: future provider event IDs and idempotency state; no fake events during launch.

Store monetary values in integer minor units with ISO currency codes. Do not store card numbers or security codes.

## Quota correctness

- Server-side check and atomic reservation/decrement; never trust client-side balances.
- Idempotency key per AI request to prevent duplicate charges.
- Record usage only after a clearly defined billable success point; release reservations on failure.
- Rate-limit account, IP and device signals without treating IP as identity.
- Provide clear errors for exhausted allowance and transient provider failures.
- Add admin adjustment/audit capability before public cloud quota launch.

## Payment activation gate

Payments may be enabled only after explicit owner approval and completion of:
1. Provider selection and account verification.
2. Legal, tax, refund and cancellation policy review.
3. Signed webhook verification and idempotent event processing.
4. Subscription lifecycle handling (renewal, cancellation, grace period, refund, chargeback).
5. Reconciliation and support workflow.
6. End-to-end sandbox tests and controlled production test.
7. Pricing and quota margin review.
8. Feature flag and kill switch verification.

Until all gates pass, payment routes remain hidden and server-side checkout returns a disabled response.
