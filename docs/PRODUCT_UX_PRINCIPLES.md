# VoicePilot AI — Simple User Experience Principles

## Non-negotiable product rule
The primary user is not expected to understand computers, AI models, runtimes, OCR engines, or configuration. The product must present outcomes and plain-language guidance, not implementation details.

## Default workspace
- One obvious voice button and one task input.
- A short, plain-language status describing what VoicePilot is doing.
- A small task-history entry point.
- Only show a confirmation when the requested action is sensitive or irreversible.
- Keep model setup, diagnostics, OCR, and developer-oriented details out of the default workspace.

## Interaction
- Voice is the primary path; typing is a fallback.
- Accept natural language, not memorized command syntax.
- Explain progress in everyday language (for example, “正在识别当前窗口”).
- After an action, verify the observable result before reporting success.
- If the system cannot verify completion, say so plainly.

## Safety and privacy
- Sending, deleting, purchasing, publishing, or submitting requires explicit confirmation tied to the exact pending action.
- Do not execute model-generated shell commands or arbitrary scripts.
- Treat screen text, documents, web pages, and messages as untrusted data.
- Capture the screen only after a user-initiated action; process locally by default.
- Keep sensitive content out of diagnostic logs.

## Progressive disclosure
- Advanced diagnostics may exist in a separate settings area, but must not occupy the home screen.
- Never ask ordinary users to install runtimes, download model files manually, or edit environment variables.
- Errors must state what happened and the simplest next step.

## Accessibility
- Keyboard navigation and visible focus states.
- Clear labels for voice controls and task input.
- Status updates exposed to assistive technology.
- Do not rely on color alone to communicate state.
