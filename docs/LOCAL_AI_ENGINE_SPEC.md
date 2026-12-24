# VoicePilot AI — Local AI Engine Specification

## Objective

Remove the requirement that ordinary users install and configure Ollama. VoicePilot should manage its own local inference runtime and model lifecycle, while keeping model downloads transparent and user-controlled.

## Proposed implementation

- Tauri 2 desktop shell remains.
- Evaluate llama.cpp as a managed sidecar/runtime using GGUF models.
- Rust owns process lifecycle, health checks, model registry, download/resume, hash verification and safe shutdown.
- React calls typed Rust commands; it must not launch arbitrary processes or construct shell commands.
- Runtime and model files live in an application-managed data directory, not inside the installer bundle.

## Model strategy

Initial candidates:
- General planning: Qwen3 4B GGUF, quantized Q4_K_M as the quality target.
- Lower-memory fallback: Qwen3 1.7B GGUF, quantized variant selected after benchmark.
- Vision: evaluate a separately packaged/downloaded vision-capable GGUF model. A text-only model must never be advertised as image understanding.

Model choice is provisional until Windows CPU/RAM benchmarks, licensing review and representative Chinese/English task evaluation are complete. Do not claim GPU acceleration on unsupported hardware.

## First-run UX

1. Detect OS architecture, available RAM and available disk space.
2. Explain the selected model, approximate download size and storage requirement before download.
3. Let the user choose download now or later; do not silently download large model weights.
4. Show progress, pause/resume, retry and cancel.
5. Verify SHA-256 before activation.
6. Keep the previous working model until a replacement passes health checks.
7. Provide a clear option to remove downloaded models and show their disk usage.

## Runtime requirements

- Pin runtime and model versions; maintain a manifest with source URL, license, version, expected SHA-256 and size.
- Verify downloads over HTTPS and verify hash before use.
- Use bounded memory/context settings based on detected hardware.
- Prevent multiple competing runtime instances.
- Use local loopback communication only where required; bind narrowly and reject non-loopback access.
- Do not log prompts, images or file contents by default.
- Fail safely when model files are corrupt, incomplete or incompatible.

## Distribution and licensing

Before shipping binaries or model weights, review the exact llama.cpp license, build configuration, model license, attribution and redistribution terms. Prefer downloading model weights directly from the publisher or an approved mirror after explicit user consent. Keep notices and license texts with distributed components.

## Migration from Ollama

1. Introduce a provider-neutral LocalModelProvider interface.
2. Keep the existing Ollama adapter temporarily for development compatibility.
3. Implement llama.cpp adapter and automated runtime tests.
4. Benchmark supported Windows hardware and validate Chinese/English planning quality.
5. Add model download manager and first-run UX.
6. Switch default only after tests pass; retain a documented rollback path.
7. Remove Ollama prerequisite from user-facing documentation only after the managed runtime is proven on real Windows devices.

## Release gate

No release may claim “no external model setup required” until a clean Windows machine can install VoicePilot, download the model through the app, run an offline task, restart successfully, and uninstall/remove model data cleanly.
