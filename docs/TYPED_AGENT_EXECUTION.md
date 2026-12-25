# Typed Desktop Agent Execution Contract

Status: initial implementation landed in the repository; **not yet built or verified on Windows**. The current executor supports only focus-control, click-control and type-into-focused-control actions.

## Goal

Connect natural-language task understanding to native Windows automation without allowing model output to become arbitrary operating-system instructions.

## Trust boundaries

- User speech transcript: task input, not policy.
- UIA/window observations: untrusted environment data.
- Local model output: untrusted proposal; parse and validate before any action.
- Native executor: the only component allowed to call Windows automation APIs.
- No shell, PowerShell, arbitrary process execution, arbitrary filesystem access, or model-authored scripts.

## Initial action allowlist

The first executor iteration should support only actions with a native implementation and measurable preconditions:

1. `focus_control`: exact control name and type; target must be unique, visible, enabled and in the foreground process. Implemented; Windows verification pending.
2. `click_control`: exact control name and type; same target constraints; use UIA Invoke/Toggle/Expand patterns only. Implemented; Windows verification pending. Sensitive controls require matching explicit user intent.
3. `type_into_focused_control`: text payload only; re-observe and require a focused, enabled, non-password text control in the same foreground process. Implemented; Windows verification pending.
4. `window_action`: one of activate, maximize, minimize, restore; target must uniquely match a visible window.
5. `open_website`: defer until URL policy and browser foreground behavior are unified with the executor. Do not let the model choose arbitrary schemes or local/network destinations.

Do not add generic keypress, arbitrary coordinate click, file path, shell, or process-launch action to the model schema in the first iteration.

## Proposed JSON contract

```json
{
  "schemaVersion": 1,
  "summary": "Short description",
  "targetProcess": "notepad.exe",
  "actions": [
    {
      "type": "focus_control",
      "controlName": "Find",
      "controlType": "edit"
    },
    {
      "type": "type_into_focused_control",
      "text": "example text"
    }
  ]
}
```

Validation requirements:
- Maximum 6 actions per plan.
- Maximum 120 characters for summary/control names.
- Maximum 1,998 characters for each text payload (the native text command adds a two-character prefix).
- Reject unknown action types and unknown fields.
- Reject empty strings, control type values outside the allowlist and invalid process names.
- Do not execute a partial plan if validation fails.
- The executor must re-check the foreground process and control state before each action.
- The executor must stop on the first error; no automatic retries for actions with side effects.
- The executor must check a task cancellation token between actions.
- A completed UIA Invoke call is not proof that a message was delivered, a payment completed, or a document was saved. Report only observed facts.

## Execution and verification

Each action needs a typed precondition, native operation and postcondition. If a postcondition cannot be observed reliably, report the operation as issued rather than completed. Any foreground-window change invalidates the plan unless a future explicitly typed action has a validated transition contract.

## Cancellation

A native cancel command and front-end stop-session hook are implemented. Cancellation is cooperative between native actions. It can prevent subsequent actions and new recording, but cannot guarantee rollback of an API call already in progress or an external side effect already accepted by another application.

## Tests required

- Schema accepts only known action variants and rejects unknown fields.
- Bounds reject oversized plans and text.
- Duplicate exact control matches are rejected.
- Hidden, disabled, password and offscreen controls are rejected.
- Foreground process changes stop execution.
- Failed postcondition stops remaining actions.
- Cancellation between steps prevents the next action.
- Model prompt-injection text in UI observations cannot alter the allowlist or policy.
