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

**Decision:** Prioritize recognition accuracy and use Tencent Cloud ASR as the initial Chinese recognition provider. Do not spend implementation time benchmarking multiple vendors. Keep the provider adapter replaceable. Cloud ASR is used only for speech-to-text; task understanding, policy checks, desktop actions and post-action verification remain inside VoicePilot.

**API choice:** Use Tencent Cloud's one-shot `SentenceRecognition` API for short utterance clips. The user starts the voice session explicitly; VoicePilot captures a bounded utterance, detects a pause, sends that clip for recognition, executes the recognized command, and then continues the session. No background microphone capture or continuous audio upload is allowed.

**Free-only hard gate:**
- Do not enable postpaid billing, auto top-up, paid packages or automatic paid fallback.
- A local rolling 30-day cap of 4 hours and 4,000 requests is a conservative application guard, not an authoritative Tencent account quota.
- The user must verify that postpaid billing is disabled in Tencent Cloud Console and must not purchase a resource package that can trigger paid usage.
- If the local guard is reached, stop cloud requests. The app must not silently switch to a paid provider.
- Tencent account-level remaining quota is not currently queried by the app; therefore no implementation can guarantee free use if the account has other consumption or paid resources enabled.

**Privacy and security:**
- Capture only after the user explicitly starts the voice session.
- Stop microphone tracks immediately when the user stops; an already submitted HTTPS request cannot be recalled.
- Disclose that Tencent Cloud receives each completed utterance for speech recognition.
- Store SecretId/SecretKey only in Windows Credential Manager; never place secrets in frontend code, logs or the repository.
- The ASR provider returns text only. VoicePilot remains responsible for understanding and executing commands.

**Current implementation status:** Tencent one-shot recognition is wired into the Windows desktop continuous voice-session path when credentials are configured. Without credentials, the existing WebView SpeechRecognition path remains available. The native adapter, Windows credential integration and audio capture still require Windows compilation and real-device/API verification.

## 2026-12-25 — Speech audio transport contract

**Decision:** Normalize user-requested microphone clips to PCM16, 16 kHz, mono WAV before provider adapters. Keep capture bounded to 30 seconds per clip and 1 MB per encoded WAV. Native validation rejects malformed, oversized, wrong-rate, stereo, non-PCM or out-of-range audio before any provider request.

**Implementation:** `src/services/speechAudio.ts` captures only after an explicit call, converts browser-recorded audio to the normalized WAV format, and always stops microphone tracks. `src-tauri/src/speech_recognition.rs` validates the encoded WAV before the Tencent adapter sends it. The browser capture layer does not persist the audio.


## 2026-12-25 — Tencent ASR implementation correction

The initial provider choice is Tencent Cloud ASR; vendor-to-vendor benchmarking is skipped. Tencent's current billing documentation lists 5 hours/month for standard real-time ASR and 5,000 calls/month for one-shot recognition. The first adapter uses the one-shot `SentenceRecognition` API because it accepts short WAV clips directly and is simpler to secure than exposing a signed WebSocket URL. The app stores SecretId/SecretKey in Windows Credential Manager and applies a conservative rolling 30-day local cap of 4 hours. This local cap is not an authoritative account quota; the owner must disable postpaid billing in Tencent Cloud Console. The adapter and settings UI are committed but have not yet been compiled or tested with real credentials. The TC3 request construction was checked against Tencent's published signing format; the canonical-header blank line is intentional. A missing Rust `Serialize` import was fixed in commit `13e6b786`. No Windows build or real Tencent API call has been verified.


## 2026-12-25 — Tencent ASR continuous session wiring

The Windows desktop voice-session toggle now checks whether Tencent credentials are present. When configured, it uses microphone clips with voice-activity/silence detection, sends each completed utterance to Tencent SentenceRecognition, and passes the returned text into the existing VoicePilot command execution queue. Stopping the session aborts active microphone capture; a cloud HTTP request already submitted cannot be recalled, but no subsequent clip is captured or uploaded after stop. If Tencent credentials are absent, the existing WebView SpeechRecognition path remains the fallback. This code has not yet passed a Windows build or real-device test.


## 2026-12-25 — Voice feedback and listening-cycle synchronization

The Tencent voice loop now waits for spoken feedback to finish (or for a bounded fallback timeout) before capturing the next utterance. Stopping the voice session cancels speech synthesis as well as active microphone capture. This reduces the chance that VoicePilot hears its own spoken response as a new command. The change is committed in `3911659e6442d2fcb6e6d9fba5595768e890576a`; it still requires Windows WebView2 testing.
