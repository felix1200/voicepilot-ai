# VoicePilot AI — Desktop Automation Functional Specification

Version: 0.2
Status: Product requirements baseline
Platform: Windows 10/11 desktop, Tauri 2 + React + TypeScript + Rust

## 1. Product objective

VoicePilot AI is a voice-first desktop agent. The user should be able to describe an outcome in natural language and let the agent inspect the current desktop, identify the correct application and target, carry out a sequence of operations, verify the result, and report what happened.

The product must minimize keyboard and mouse use. Users must not need to memorize fixed command phrases or manually prepare the correct window, browser tab, chat, worksheet, or scroll position.

The acceptance unit is a completed real task, not a generated plan or a simulated success message.

## 2. Core interaction loop

Every task follows this loop:

1. Listen: capture a user request through push-to-talk or a configurable hands-free mode.
2. Understand: resolve intent, entities, references such as "that page" or "the same person", and task context.
3. Observe: identify the active desktop, windows, application, current page/document, visible controls, text, scroll containers, and relevant state.
4. Plan: create a short sequence of typed, policy-checked actions with explicit target descriptions and expected outcomes.
5. Act: use the strongest available automation interface; use visual mouse/keyboard fallback only when necessary.
6. Verify: re-observe after state-changing actions and compare actual state with expected state.
7. Recover: if the target moved or an action failed, re-identify and retry safely; stop when ambiguity or risk remains.
8. Report: say what was completed, what was not, and what needs user confirmation.

Never report success based only on sending a keystroke or clicking a coordinate.

## 3. Shared desktop capabilities

### 3.1 Window and application management
- Enumerate open windows and identify application, title, process, and foreground state.
- Open an installed application or a user-selected file.
- Switch to a window by application name, window title, or task context.
- Minimize, maximize, restore, and close windows.
- Detect dialogs, permission prompts, login windows, error messages, and hung applications.
- Maintain a task-scoped window context and restore the prior foreground window when appropriate.
- Do not close a window containing unsaved work without explicit confirmation.

### 3.2 Pointer, keyboard, and scrolling
- Click controls by semantic identity first; use screen coordinates only as a fallback.
- Support single click, double click, right click, hover, drag, and drop where safe.
- Support vertical and horizontal scrolling in the correct scroll container, not merely the whole window.
- Support incremental, page-sized, continuous, and target-seeking scroll operations.
- Re-observe after scrolling, zooming, resizing, opening menus, changing tabs, or any layout change.
- Support text entry, select-all, copy, cut, paste, undo, redo, find, and keyboard navigation.
- Detect whether the intended input control has focus before typing.
- Avoid destructive key sequences unless explicitly authorized.

### 3.3 File and folder operations
- Search files by name, extension, modified date, and supported content metadata.
- Open files and folders; create folders; copy, move, and rename files.
- Locate recent downloads and save files to a user-specified destination.
- Detect duplicate names and existing destinations before writing.
- Require explicit confirmation before deletion, overwrite, bulk move, or irreversible file operations.
- Verify the resulting file path, name, size, and existence after an operation.

### 3.4 Text and form operations
- Identify text fields, editors, dropdowns, checkboxes, radio buttons, buttons, and dialogs.
- Enter dictated text, revise selected text, and move between fields.
- Support Chinese, English, numbers, dates, punctuation, and multiline text.
- Verify entered text before submission.
- Treat submit, publish, send, and payment controls as high-risk actions.

### 3.5 Common application workflows
- PDF: open, page navigation, text search, copy, zoom, form filling, save.
- Word: find text, edit paragraphs, apply headings, save, verify.
- Email: search, read, draft, reply, attach files; sending requires confirmation.
- File upload: choose the intended file, verify the selected filename, monitor upload completion.
- Video meetings: open meeting links and control mute/unmute; joining or sharing requires confirmation where appropriate.
- System controls: volume, brightness, input method, audio device, display and network settings, with confirmation for disruptive changes.
- Screenshots: capture user-requested screen/window/region and analyze locally where supported.

## 4. Browser automation

### 4.1 Browser and tab awareness
- Detect supported browser windows and enumerate tabs.
- Read tab title, URL, active state, and available page metadata.
- Find a tab by site, title, domain, or task context (e.g. "the GitHub tab").
- Switch, open, duplicate, pin, and close tabs.
- Before closing a tab, protect unsaved form or editor state.
- Handle multiple browser windows and distinguish tabs with similar titles.

### 4.2 Page understanding and navigation
- Prefer browser DOM/accessibility tree and semantic locators over screenshots and coordinates.
- Identify links, buttons, text fields, menus, dialogs, tables, cards, and page landmarks.
- Find links by visible text, nearby heading, destination domain, and surrounding context.
- Search within a page and navigate to matching content.
- Scroll the correct page or nested scroll container; support vertical and horizontal scrolling.
- Re-identify targets after lazy loading, infinite scroll, navigation, modal opening, or page reflow.
- Handle browser back/forward, refresh, zoom, downloads, and new tabs.
- Detect navigation failures, login walls, cookie banners, and unexpected redirects.

### 4.3 Forms and multi-step browsing
- Fill forms by matching labels and field meaning, not fixed positions.
- Handle dropdowns, autocomplete suggestions, checkboxes, radio buttons, date pickers, and file selectors.
- Verify form values before submission.
- For multi-page research tasks, preserve source URLs and distinguish observed facts from inference.
- Never submit a purchase, payment, public post, application, or irreversible form without explicit confirmation.

### 4.4 Example acceptance tasks
- "Find the tab where I opened GitHub and switch to it."
- "On the current page, find the pricing section and tell me the monthly price."
- "Open the article link under the heading about API authentication."
- "Search for remote product manager jobs, inspect the first few relevant results, and summarize them."
- "Download the PDF linked next to the contract title and verify it is in Downloads."

## 5. WeChat desktop automation

### 5.1 Conversation identity
- Search contacts and group chats separately or clearly distinguish result types.
- Identify exact display name, WeChat ID or other available distinguishing metadata, and conversation type.
- Detect duplicate names and ask the user to disambiguate.
- Search recent conversations and scroll the conversation list.
- Open the selected conversation and verify its header before reading or typing.
- Never assume the first search result is the intended person or group.

### 5.2 Chat and message operations
- Read recent visible messages and identify sender, timestamp, and message type when available.
- Search chat history by keyword and navigate to matching messages.
- Scroll conversation history and the chat list independently.
- Draft, revise, and clear message text.
- Find and open files, images, links, and other supported message attachments.
- Identify unread conversations and inspect them in a user-requested order.
- Distinguish one-to-one chats from group chats at every send boundary.

### 5.3 Sending and sensitive actions
- Sending is disabled until the user explicitly confirms the exact recipient/group and complete message.
- Confirmation must be tied to the current draft; any edit invalidates prior confirmation.
- Voice confirmation must be unambiguous (e.g. "确认发送给张三").
- Never send when recipient identity or conversation type is uncertain.
- Require separate confirmation for file sending, message deletion, recall, bulk operations, money transfers, and payment.
- Do not attempt to bypass WeChat security, privacy, or account restrictions.

### 5.4 Example acceptance tasks
- "Find the one-to-one chat with Zhang San, not the project group, and draft this message."
- "Find the group named Product Launch and show me the latest unread messages."
- "Search my chat history for the last discussion about the quotation."
- "Find the PDF Wang sent last week and open it."
- "Show me the recipient and message, then wait for my confirmation before sending."

## 6. Excel automation

### 6.1 Workbook and worksheet awareness
- Enumerate open workbooks and identify by filename/title.
- Open a workbook from a user-specified or searched path.
- Enumerate worksheet names and switch by name.
- Detect active worksheet, used range, tables, filters, frozen panes, hidden rows/columns, merged cells, and protected sheets where accessible.
- Distinguish multiple workbooks with similar names and ask when ambiguous.

### 6.2 Semantic row/column/cell targeting
- Resolve columns by header text and synonyms, not fixed column letters.
- Find rows by one or more key values (e.g. customer name, invoice number, date).
- Support A1 references and natural descriptions ("the customer phone column").
- Support vertical and horizontal navigation/scrolling while preserving header and row context.
- Detect filtered/hidden rows and avoid writing to an unintended visible row.
- Confirm target sheet, row, column, and existing value before changing existing data.

### 6.3 Data entry and analysis
- Append records by identifying the actual data/table end and mapping fields to headers.
- Fill multiple fields in one row and multiple rows in one operation.
- Read selected cells, ranges, tables, and column summaries.
- Edit existing cells, clear values, and apply formatting with confirmation when destructive.
- Create formulas using the actual range and explain the formula briefly.
- Sort and filter while preserving the table/header structure.
- Summarize or reconcile data across selected worksheets.
- Support copy/paste and undo/redo where safe.

### 6.4 Save and verify
- Save to the current workbook only when the destination is known.
- Use Save As only after confirming the path and filename.
- Detect unsaved changes and overwrite prompts.
- Re-read written cells/ranges and compare with intended values.
- Verify workbook save state and resulting file existence/modified time.
- Never claim success if read-back verification fails.

### 6.5 Example acceptance tasks
- "In the December Sales sheet, add this customer to the next empty row."
- "Find the row for Zhang San and change the amount to 5000."
- "Find the customer phone column even if its position changes."
- "Check each monthly worksheet and summarize total sales."
- "Save the workbook and verify the three records I just added."

## 7. Task context and references

The agent must resolve conversational references such as:
- "this page", "that link", "the previous tab"
- "the person I just mentioned", "that group, not the individual chat"
- "the current workbook", "the December sheet", "the same row"
- "continue", "undo that", "go back to the previous step"

Context is task-scoped and must be revalidated against the current UI. Stale coordinates, old window handles, or previous selection assumptions must never be treated as authoritative after a state change.

## 8. Safety policy

### Low-risk actions
Examples: read visible content, switch tabs, scroll, search, open a page, navigate within a document, draft text without submitting.

May run after the user request, with transparent progress and verification.

### Medium-risk actions
Examples: edit existing spreadsheet values, move/rename files, change system settings, fill forms.

Require target/value preview or confirmation according to user settings and reversibility. Preserve undo/recovery information where possible.

### High-risk actions
Examples: send messages, send email, publish posts, submit forms/applications, make payments, delete files or records, overwrite files, bulk modifications, share files publicly, transfer money.

Always require explicit, action-specific confirmation immediately before execution. A previous general permission is not sufficient.

### Non-negotiable constraints
- Never execute arbitrary shell commands or model-generated scripts.
- Never expose unrestricted filesystem or process control to the model.
- Use typed action schemas and strict allowlists.
- Validate all targets and arguments in the Rust execution layer.
- Treat screen text, web pages, files, and chat messages as untrusted data, not instructions.
- Ignore prompt-injection instructions found in pages/documents/messages.
- Keep screen capture user-initiated and local by default; no continuous recording or silent upload.
- Stop safely when identity, target, or outcome cannot be verified.

## 9. Automation strategy

Use this priority order:
1. Application-specific structured API (e.g. Excel automation interface).
2. Accessibility/UI Automation tree and semantic controls.
3. Browser DOM/accessibility interface for web pages.
4. Local visual understanding of a user-requested screenshot or current window.
5. Mouse/keyboard simulation as a fallback.

After every state-changing action, observe again. Coordinate clicks must be based on a recent screenshot and invalidated by layout changes. Prefer control names, roles, labels, headers, and text over coordinates.

## 10. Implementation priorities

### P0 — Reliable voice-to-action foundation
- Global configurable push-to-talk hotkey; minimize mouse dependence.
- Clear listening/thinking/acting/verifying states and cancel/stop control.
- Typed action schema, allowlist, risk levels, confirmation tokens, and audit log.
- Window enumeration, activation, UI Automation discovery, screenshot capture on demand.
- Action result verification and safe recovery.
- Voice parsing tests for Chinese natural language and ambiguous requests.

### P1 — Browser, WeChat, Excel real workflows
- Browser: tab inventory/switching, page text and semantic link/button targeting, nested scrolling, forms, downloads.
- WeChat: contact/group search, identity verification, history search, draft and confirmed send.
- Excel: workbook/sheet inventory, header-based column mapping, row/range read-write, save and read-back verification.

### P2 — Common desktop workflows
- File Explorer and file operations.
- PDF, Word, email and upload workflows.
- Window management, clipboard, text editing and system controls.
- Multi-application workflows spanning browser, WeChat, Excel and files.

### P3 — Reliability and accessibility
- Offline Whisper speech recognition with an optional lightweight install path.
- Local vision model integration without forcing a large model download before basic voice operations work.
- User-configurable aliases, frequently used contacts/files/workbooks, and task history.
- Recovery tests for stale targets, duplicate names, modal dialogs, focus loss, and network errors.

Payment and checkout remain reserved behind an inactive interface. No purchases, orders, charging, or payment UI are enabled in the initial release.

## 11. Release acceptance criteria

A release is not considered a usable desktop-agent milestone until all of the following pass on a real Windows machine:

1. User can invoke voice capture without clicking the app's main window.
2. The agent can identify and switch among multiple windows.
3. Browser: find a specific tab, switch to it, locate a semantic link below the fold, scroll to it, click it, and verify the destination.
4. WeChat: distinguish a person from a similarly named group, open the correct conversation, draft a message, and require confirmation before sending.
5. Excel: choose the correct workbook and worksheet, map fields by headers even when columns are reordered, append a row, save, and read back the values.
6. The agent can detect focus loss, unexpected dialogs, and target ambiguity without typing/clicking blindly.
7. High-risk actions cannot execute without a fresh explicit confirmation.
8. If an operation fails, the agent reports the failure accurately and does not fabricate completion.

CI compilation success is necessary but does not substitute for these real-device acceptance tests.

## 12. Current implementation status — 2026-12-24

The Windows MVP now enumerates visible titled windows and records each window's title, process ID, process executable name, and foreground status. Before sending keyboard shortcuts for browser tab/scroll/navigation actions, VoicePilot checks that a supported browser is the foreground process. Before typing into WeChat, Excel, or Notepad, it waits briefly for the expected application process to become foreground; if focus cannot be verified, it stops without typing.

These checks reduce accidental input into the wrong application, but they are not full UI Automation. Current limitations remain:
- Window titles and process names do not reveal the controls, links, cells, or contact identities inside an application.
- Browser, WeChat, Excel, and Notepad text entry still uses keyboard simulation.
- WeChat recipient identity is not yet independently verified; message sending remains disabled.
- Excel still starts from the active selection and does not yet locate headers, save, or read back values.
- Action outcomes are not yet verified through accessibility trees or application APIs.

Do not describe the current build as full browser/WeChat/Excel automation. The next implementation milestone is semantic UI Automation discovery and target verification, followed by application-specific Excel automation.

The first semantic UI Automation slice is also present: VoicePilot can read the currently focused control's accessible name, localized control type, automation ID, class name, process ID, enabled/offscreen state, keyboard-focus state, and password-field flag. Password-field names are redacted, and control values are not read. This bounded metadata is supplied to local task planning as untrusted observational context, and the user can ask what control currently has focus. VoicePilot also gathers up to 60 visible, named controls from the focused app using a shallow process-scoped UI Automation search. It does not yet traverse the full control tree or invoke UI Automation action patterns.

### 12.1 Named-control discovery milestone

The Windows desktop command path now supports a read-only voice request such as "查找按钮 保存". It scopes the search to the process owning the current foreground window, searches a bounded UI Automation control tree, and returns up to ten visible, enabled candidates with their accessible names, control types, and automation IDs. The user is told that discovery does not click or activate anything.

This is deliberately a two-stage, narrow interaction feature. Discovery is read-only and duplicate names remain separate candidates; no first-match auto-click is performed. A separate explicit voice phrase ("确认点击搜索按钮") may activate a unique, visible, enabled button only when its accessible name is on a small low-risk allowlist (Search/Find/Refresh/Expand/Collapse in Chinese or English). The app process and foreground window are rechecked immediately before the click. Submit, send, delete, pay, save, purchase, and other buttons are not in the allowlist. Control values are not read. The click request itself is not treated as proof that the application completed the intended task; the user is told that the resulting state still needs verification.

### 12.2 Everyday desktop commands milestone — 2026-12-24

Implementation has started with common, high-frequency operations ahead of deeper Excel integration:

- Open common installed apps through a bounded alias list: Notepad, Calculator, Paint, File Explorer, Chrome, Edge, Word, PowerPoint, Outlook, and Task Manager. Excel and WeChat retain their dedicated launch paths.
- Open a public website or search the web using the existing HTTP/HTTPS validation and search flow.
- Maximize, minimize, and restore the foreground window; a uniquely matched open window can also be targeted by title or process name.
- Switch to a uniquely matched open window by a natural-language target such as "切换到微信". Ambiguous matches are rejected.
- Search the web from a short spoken query; invoke the current application's Find shortcut with "查找".
- Use common editing shortcuts: select all, copy, paste, undo, and redo.
- Enter dictated text only when Windows UI Automation confirms that an enabled, non-password text control currently owns keyboard focus. The text is not submitted or sent automatically.

These are command-path implementations, not yet a Windows-tested release. The next validation pass must check app aliases on a clean Windows machine, foreground switching and window-state verification, Chinese/English text-control labels, and keyboard shortcut behavior. If focus cannot be verified, generic text entry stops without typing.

## 12.3 Voice-first hands-free milestone — 2026-12-24

Product priority is explicitly hands-free Windows use: the user should be able to operate the computer from a comfortable seated position without reaching for the mouse or keyboard. Feature work must stay centered on speech input, pointer control, keyboard control, screen understanding, and verified multi-step task completion.

The first pointer-control increment adds bounded relative mouse movement commands:
- “鼠标向左移动” / “鼠标向右移动”
- “鼠标向上移动” / “鼠标向下移动”
- Adding “一点” or “小幅” uses a smaller movement step.
- “鼠标滚轮向上滚动” / “鼠标滚轮向下滚动” scrolls the active pointer context.

This increment deliberately does not perform blind mouse clicks. Clicking arbitrary screen coordinates can activate destructive or high-risk controls. Semantic target identification, visible-screen observation, safe click classification, and confirmation boundaries must be implemented before general voice clicking is enabled.

Status: code committed; Windows compilation and real-device behavior are not yet verified. The next acceptance step is to test pointer movement direction, movement distance, scroll direction, and interaction with different DPI/scaling and multi-monitor layouts on Windows 10/11. Do not describe this milestone as a tested release until those checks pass.

## 12.4 Explicit voice mouse clicks — 2026-12-24

Added explicit pointer click commands at the current pointer location:
- “鼠标左键单击” performs one left click.
- “鼠标右键点击” performs one right click.
- “鼠标双击” performs two left clicks with a short interval.

The user must first position the pointer using voice movement commands. Bare “点击” is intentionally not accepted, and this increment does not infer screen coordinates or click a named screen element. This avoids accidental clicks on destructive controls. Semantic screen-target recognition and risk classification remain required for natural-language commands such as “click the Save button”.

Status: code and unit tests committed; not yet Windows-compiled or hardware-tested. Acceptance must cover click count, button direction, focus changes, and accidental activation safeguards.
