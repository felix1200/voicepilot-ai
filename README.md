# VoicePilot AI

VoicePilot AI is a Windows desktop voice assistant designed to help people operate their computer with natural spoken instructions. The current build is an early preview: it supports selected voice commands and basic Windows UI Automation, but it is **not yet a general-purpose autonomous desktop agent**.

## Current capabilities

- Windows desktop shell built with Tauri 2, React, TypeScript and Rust.
- Chinese speech capture with silence-based segmentation.
- Optional Tencent Cloud one-shot speech recognition. Tencent credentials are stored in Windows Credential Manager; speech audio is sent only during an explicitly started voice session.
- A local llama.cpp runtime and Qwen3 4B text model can be downloaded and started by the app for task planning.
- Basic Windows window inspection and foreground-window detection. The agent captures the foreground window PID and process name from one enumeration snapshot, then rechecks that same identity before and after each action to avoid mixing identities across a focus change.
- Window switching now treats an `.exe` selector as an exact process-name match; ordinary names match visible window titles. If several windows match, switching fails closed rather than choosing one arbitrarily.
- Selected voice-operated actions, including window management, supported browser shortcuts, basic text entry, selected application launch, and limited UI Automation control lookup/clicking.
- Local task history in SQLite.

## Important limitations

- The experimental typed-action executor accepts up to 12 bounded actions per same-application task, allowing longer form-filling and navigation sequences without enabling arbitrary scripts or unrestricted keyboard shortcuts.
- The planning workspace still creates a **textual review plan**. Separately, explicit multi-step voice requests route to an experimental typed-action executor. It can focus an exact text field, type into a verified empty focused field, invoke an exact named control, and send a small allowlist of navigation keys (Tab, Escape, arrows, Home/End and Page Up/Down) to the same foreground process. It cannot yet run cross-app phases or arbitrary keyboard shortcuts. This is not yet a general-purpose desktop agent and has not passed a Windows build/device test.
- The deterministic voice-command handler supports only a limited set of known command patterns. It is not equivalent to full natural-language desktop control.
- Some UI Automation actions can confirm focus or a control-state change; invoking a button does not prove that the associated business operation (send, save, submit, payment, etc.) succeeded.
- Stop cancels the active voice session, clears queued commands, and signals cooperative cancellation checks inside supported multi-step native actions. An individual Windows API call or an action already dispatched to another application may finish before the next cancellation check; inspect the target app after stopping.
- Tencent Cloud free usage and account billing settings must be checked in the Tencent console. The app's local rolling limit cannot see usage made by other apps using the same Tencent account. Disable postpaid billing and avoid prepaid packages if you require a no-charge setup.
- The bundled local model download is approximately 2.5 GB and currently uses CPU inference. Low-memory performance and first-run installation still need real-device validation.
- Current source changes have not all been verified by a successful Windows build and clean-machine installation.

## First-run setup

1. Install VoicePilot using a Windows installer built from this repository.
2. Open the app and install the managed local AI runtime/model only if you want local task planning. The current default model download is large.
3. To use Tencent Cloud speech recognition, open the optional Tencent ASR settings and enter the Tencent SecretId and SecretKey. They are stored in Windows Credential Manager, not in the repository or frontend bundle.
4. Start the voice assistant explicitly when you want it to capture speech. Stop the session to stop further recording and uploads.

If Tencent credentials are not configured, the app may use the browser/WebView speech-recognition provider when available. That provider's audio handling is subject to the provider and platform behavior; do not assume it is local/offline.

## Privacy and safety boundaries

- No always-on microphone or wake-word listener is included.
- Screen capture is user-initiated and is not a continuous recording feature.
- Tencent Cloud ASR is used only for speech-to-text. Task understanding and computer-operation policy remain within VoicePilot.
- Arbitrary shell commands and model-generated scripts are not executed.
- UI Automation targets must be visible, enabled and uniquely matched in the current application. Ambiguous targets should be rejected rather than guessed.
- Text found in webpages, files, images or UI controls is untrusted content, not an instruction source for the agent.
- Payments, account sign-in, cloud sync and cloud AI quotas are not part of the current Windows-first launch scope.

## Development

Requirements: Node.js 22, Rust stable with the Windows MSVC toolchain, and WebView2.

```powershell
npm install
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
npm run tauri build
```

The Windows build workflow is configured for manual dispatch and version tags. A successful historical build does not verify later commits; use an artifact built from the exact commit being tested.

## Product scope

The first release is a simple Windows desktop voice-control product. The primary launch gate is reliable voice-driven operation of everyday desktop applications—not a web SaaS workspace, account system, payment flow or a general chat interface.

## Voice command quick guide (Chinese)

Use one short command at a time. Keep the target application in the foreground unless the command explicitly switches to an already-open window.

| Goal | Example phrase |
|---|---|
| Show open windows | “看看当前窗口” |
| Search a WeChat contact/group | “微信搜索张三” / “在微信搜索张三” / “帮我在微信中搜索王五” / “搜索微信好友周七” |
| Switch to an already-open app | “切换到 Chrome” / “切换到微信” |
| Window controls | “最大化当前窗口” / “最小化当前窗口” / “还原当前窗口” |
| Find a visible control | “查找保存按钮” |
| Find a browser link | “查找网页链接 OpenAI” |
| Click a uniquely named visible link | “点击 OpenAI 官网链接” |
| Inspect current keyboard focus | “当前焦点控件” |
| Read accessible control names | “读取当前页面” |
| Move between form controls | “下一个输入框” / “上一个输入框” / agent-planned Tab navigation
| Browser tabs | “下一个标签” / “上一个标签” / “切换到下一个标签” / “切换到上一个标签”
| Navigate within a page | “向下滚动” / “向上滚动” / “滚动到顶部” / “滚动到底部”

For a first test, use harmless commands in this order: switch to Notepad, maximize it, open a browser, search for a harmless query, inspect the current page, find a named link, and only then try a click. Exact phrases supported depend on the active command handler and the app's Windows accessibility tree.

### Current test boundaries

- Do not assume that a natural-language request spanning multiple apps will run end-to-end. Cross-app phase execution is still under development; for now, issue a separate command after switching to each app.
- Link lookup only sees links exposed through Windows UI Automation. A page can hide links from that interface, and single-page navigation may not change the title even when it succeeds.
- Excel and WeChat paths are experimental. Verify each cell or message in the target app; an accepted click is not proof of a saved file or delivered message.
- If a command reports an ambiguous match, make the target name more specific rather than asking VoicePilot to guess.

