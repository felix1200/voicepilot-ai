# Data Model — Initial Draft

Server database is PostgreSQL. Names are logical; exact DDL and provider-specific auth tables are deferred until ADR-002 and ADR-001.

## Identity and devices

- `users`: id, email, display_name, status, created_at, updated_at.
- `auth_identities`: id, user_id, provider, provider_subject, email_verified, created_at. Unique(provider, provider_subject); account linking must require verified ownership and resist duplicate-email collisions.
- `devices`: id, user_id, device_public_key, device_name, app_version, last_seen_at, revoked_at, created_at.

## Plans and entitlements

- `plans`: id, code, name, is_active, version, created_at.
- `plan_entitlements`: id, plan_id, feature_key, limit_value, limit_unit, reset_period, enabled.
- `user_entitlement_overrides`: id, user_id, feature_key, limit_value, expires_at, reason, created_by.
- Local model usage is represented as enabled/unmetered at the product entitlement layer; it is still subject to local device capability.

## Usage and quota ledger

- `usage_reservations`: id, user_id, device_id, feature_key, idempotency_key, reserved_units, unit, status, expires_at, created_at.
- `usage_ledger`: id, user_id, reservation_id, event_type, units_delta, unit, provider, model, metadata_redacted, created_at. Append-only; corrections are compensating events.
- Unique idempotency constraints prevent double reservation/settlement.

## Future billing (schema reserved, inactive at launch)

- `products`: id, code, name, active.
- `prices`: id, product_id, provider, provider_price_id, currency, amount_minor, interval, active.
- `orders`: id, user_id, provider, provider_order_id, status, currency, amount_minor, created_at.
- `subscriptions`: id, user_id, price_id, provider_subscription_id, status, current_period_start, current_period_end, cancel_at_period_end.
- `payment_events`: id, provider, provider_event_id, event_type, signature_verified, processed_at, payload_redacted. Unique(provider, provider_event_id).

## Local SQLite

- `app_settings`: key, value, updated_at.
- `task_runs`: id, created_at, completed_at, status, input_summary_redacted, model_route, result_summary.
- `action_audit`: id, task_run_id, action_type, target_app, risk_level, decision, confirmation_at, started_at, completed_at, result_code.
- `model_profiles`: id, provider, endpoint, model_id, is_default, config_redacted.
- `permission_grants`: permission_key, granted, updated_at.

Do not store raw microphone audio, screenshots, OCR text, clipboard content, or secrets in logs by default. Define retention and deletion behavior before shipping cloud sync.
