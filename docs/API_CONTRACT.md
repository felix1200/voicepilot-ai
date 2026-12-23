# API Contract — Initial Draft

**Base path:** `/api/v1`  
**Transport:** HTTPS + JSON  
**Status:** contract baseline; backend provider and deployment are not yet selected.

## Conventions

- Authenticated endpoints use a short-lived access token; refresh/session handling is provider-specific.
- All timestamps are ISO 8601 UTC.
- Errors use a stable machine-readable `code`, safe `message`, and optional `request_id`.
- Mutating requests that may be retried accept an `Idempotency-Key`.
- Client plan/usage claims are informational only. Server-side entitlements and usage ledger are authoritative.

## Initial endpoints

| Method | Path | Auth | Purpose |
|---|---|---|---|
| GET | `/health` | No | Service health |
| GET | `/me` | Yes | Account profile and status |
| GET | `/entitlements` | Yes | Effective versioned feature entitlements |
| GET | `/usage/summary` | Yes | Current quota and usage summary |
| POST | `/usage/reservations` | Yes | Reserve quota before cloud inference |
| POST | `/usage/reservations/{id}/settle` | Yes | Settle actual usage |
| POST | `/usage/reservations/{id}/release` | Yes | Release unused reservation |
| GET | `/devices` | Yes | List authorized devices |
| POST | `/devices` | Yes | Register device |
| DELETE | `/devices/{id}` | Yes | Revoke device |
| GET | `/account/export` | Yes | Request account data export |
| DELETE | `/account` | Yes | Request account deletion |
| POST | `/billing/webhooks/{provider}` | Provider signature | Reserved for future verified payment events |

## Quota reservation

Request:
```json
{
  "feature": "cloud_inference",
  "model": "provider-model-id",
  "estimated_units": 1200,
  "unit": "tokens"
}
```

Response:
```json
{
  "reservation_id": "opaque-id",
  "status": "reserved",
  "reserved_units": 1200,
  "expires_at": "2026-12-23T12:00:00Z"
}
```

The server must atomically check entitlements and available allowance before creating a reservation. Repeated requests with the same idempotency key return the same logical reservation.

## Error envelope

```json
{
  "error": {
    "code": "QUOTA_EXCEEDED",
    "message": "Cloud usage allowance has been reached.",
    "request_id": "opaque-request-id"
  }
}
```

## Billing readiness (not active at launch)

Reserve internal contracts for catalog/plans, entitlement resolution, checkout session creation, signed webhook ingestion, subscription lifecycle, refunds, and invoice/receipt history. All payment endpoints remain disabled until explicitly enabled server-side after provider and legal review.

## Security requirements

- OAuth callback state/nonce and PKCE where supported.
- Never expose provider secrets to the desktop client.
- Enforce per-account and per-device rate limits.
- Validate webhook signatures and deduplicate provider event IDs.
- Keep usage ledger append-only; corrections use compensating entries.
- Avoid sending audio, screenshots, OCR text, or clipboard data to cloud APIs unless the user explicitly invokes a feature that requires it and the UI discloses the transfer.
