# VoicePilot AI — Decision Log

## 2026-12-23 — Product direction

**Decision:** Build a dual-surface product: Web app/PWA for onboarding, cloud assistant and account services; Windows desktop app for local inference and user-approved native capabilities.

**Reason:** Browser delivery supports discoverability and low-friction trial; desktop delivers stronger local and OS integration without overstating browser permissions.

## 2026-12-23 — Local inference direction

**Decision:** Target a managed llama.cpp runtime with GGUF models rather than requiring ordinary users to install Ollama.

**Candidate models:** Qwen3 4B Q4_K_M as the quality target and Qwen3 1.7B quantized fallback; vision model evaluated separately.

**Condition:** Final model/runtime selection is subject to licensing, hardware and quality benchmarks. Do not remove Ollama compatibility or change the installer until the managed runtime passes real-device acceptance.

## 2026-12-23 — Cloud AI direction

**Decision:** Use a provider-neutral server-side AI gateway; DeepSeek Flash is a candidate low-cost provider.

**Security:** Provider keys stay server-side. Cloud processing requires authentication, explicit user choice for private attachments and server-side quota enforcement.

## 2026-12-23 — Identity

**Decision:** Google + email sign-in at launch, with a stable internal account identity and safe account linking across clients.

## 2026-12-23 — Payments

**Decision:** Reserve provider-neutral payment and subscription interfaces, but keep payments completely disabled for initial launch.

**Explicitly prohibited until owner approval:** payment processor connection, live checkout, purchase UI, card collection, paid plan activation, real billing webhooks and payment collection.

**Rationale:** Validate traffic, retention and cloud cost before introducing payment operations. Launch should not be blocked by payment integration.

## 2026-12-23 — Initial pricing hypotheses

Free is the only active launch mode. Plus $4.99/month and Pro $9.99/month are research placeholders only, not approved public pricing. Cloud free quota remains to be set after cost/abuse testing. Local inference is intended to be unlimited subject to device capacity and fair-use safeguards.

## 2026-12-24 — Windows installer CI

Latest successful run at the time of this entry:
- Workflow run: 51484361234
- Commit: 6364760595038be7f0596afab87869348d87052c
- Artifact: VoicePilot-Windows-Installer
- Artifact ID: 17727397350
- SHA-256: dd9abc4af7b0636ec4d8aaebc42859994e3e888370dad5959ba814375d240911
- Expires: 2027-01-07T01:55:45Z

CI success confirms frontend build, Rust tests, Windows installer packaging and artifact upload. It does not replace clean-machine Windows manual verification.
