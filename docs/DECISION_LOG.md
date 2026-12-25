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

## 2026-12-25 — Speech recognition quality and free-only cloud fallback

**Decision:** Speech recognition quality takes priority over insisting on offline-only recognition. Keep a local/browser recognizer where it performs well, and add a provider-neutral adapter for mainland-China cloud ASR when recognition quality or runtime compatibility requires it.

**Provider selection:** Use Tencent Cloud real-time ASR as the initial provider. This is a pragmatic choice based on its established use in high-volume consumer voice products, support for real-time streaming voice input, and a clearly advertised zero-cost new-user trial (5 hours of real-time recognition and 5,000 one-shot calls, subject to current eligibility and expiry rules). Do not spend implementation time benchmarking multiple vendors. Keep the adapter replaceable, but proceed with Tencent unless a concrete integration blocker appears.

**Free-only hard gate:**
- Cloud ASR must use free trial/free monthly resources only.
- Do not enable postpaid billing, auto top-up, paid packages or automatic paid fallback.
- When a provider's free quota is exhausted or its account could incur charges, stop cloud requests and clearly fall back to an available local recognizer or ask the user to retry later.
- Quota status must be checked before calls where the provider exposes it; otherwise configure a conservative local usage cap and fail closed.
- Do not describe a one-time trial as a recurring monthly quota.

**Privacy and security:**
- Never continuously upload microphone audio in the background.
- Only capture while the user has explicitly started a voice session; stop capture immediately when the user stops the session.
- Clearly indicate when audio is sent to a cloud ASR provider and disclose the provider in settings.
- API secrets must stay out of the frontend bundle, logs and repository; store credentials using the Windows OS credential store.
- Cloud ASR returns text only. Task understanding, policy checks, desktop actions and post-action verification remain inside VoicePilot.

**Current implementation status:** Existing voice input uses browser/WebView SpeechRecognition with automatic restart. Cloud ASR is not yet integrated. Tencent's public product page advertises a zero-cost new-user trial with 5 hours of real-time recognition and 5,000 one-shot calls, valid within the purchase month; this is a limited trial, not a permanent recurring free allowance. Confirm the account's actual entitlement and expiry before enabling requests. The integration must fail closed if the remaining free quota cannot be established.


## 2026-12-25 — Speech audio transport contract

**Decision:** Normalize user-requested microphone clips to PCM16, 16 kHz, mono WAV before provider adapters. Keep capture bounded to 30 seconds per clip and 1 MB per encoded WAV. Native validation rejects malformed, oversized, wrong-rate, stereo, non-PCM or out-of-range audio before any provider request.

**Implementation:** `src/services/speechAudio.ts` captures only after an explicit call, converts browser-recorded audio to the normalized WAV format, and always stops microphone tracks. `src-tauri/src/speech_recognition.rs` validates the encoded WAV without uploading or persisting it. This is a transport foundation only; Tencent Cloud is selected, but no cloud provider has been integrated or called yet.


## 2026-12-25 — Tencent ASR implementation correction

The initial provider choice is Tencent Cloud ASR; vendor-to-vendor benchmarking is skipped. Tencent's current billing documentation lists 5 hours/month for standard real-time ASR and 5,000 calls/month for one-shot recognition. The first adapter uses the one-shot `SentenceRecognition` API because it accepts short WAV clips directly and is simpler to secure than exposing a signed WebSocket URL. The app stores SecretId/SecretKey in Windows Credential Manager and applies a conservative rolling 30-day local cap of 4 hours. This local cap is not an authoritative account quota; the owner must disable postpaid billing in Tencent Cloud Console. The adapter and settings UI are code-complete but have not yet been compiled or tested with real credentials. The current continuous voice session still uses WebView SpeechRecognition; Tencent ASR is presently available as a separate 5-second test path, not yet the active session recognizer.


## 2026-12-25 — Tencent ASR continuous session wiring

The Windows desktop voice-session toggle now checks whether Tencent credentials are present. When configured, it uses microphone clips with voice-activity/silence detection, sends each completed utterance to Tencent SentenceRecognition, and passes the returned text into the existing VoicePilot command execution queue. Stopping the session aborts active microphone capture; a cloud HTTP request already submitted cannot be recalled, but no subsequent clip is captured or uploaded after stop. If Tencent credentials are absent, the existing WebView SpeechRecognition path remains the fallback. This code has not yet passed a Windows build or real-device test.
