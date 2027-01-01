use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::{fs, net::IpAddr, path::PathBuf, sync::{atomic::{AtomicBool, AtomicU64, Ordering}, Mutex}, time::{Duration, SystemTime, UNIX_EPOCH}};
use url::Url;
use tauri::{AppHandle, Manager};
use uuid::Uuid;

mod agent_executor;
mod local_ai;
mod local_runtime;
mod window_inspection;
mod ui_automation;
mod speech_recognition;
mod tencent_asr;
mod workflow;

static AGENT_TASK_RUNNING: AtomicBool = AtomicBool::new(false);
// Incremented when the user presses Stop; multi-step native commands check this between actions.
static VOICE_COMMAND_CANCEL_EPOCH: AtomicU64 = AtomicU64::new(0);

fn voice_command_epoch_matches(start_epoch: u64, current_epoch: u64) -> bool {
    start_epoch == current_epoch
}

#[cfg(target_os = "windows")]
fn send_unicode_text(text: &str) -> Result<(), String> {
    use winapi::shared::minwindef::UINT;
    use winapi::um::winuser::{
        SendInput, INPUT, INPUT_KEYBOARD, KEYBDINPUT,
        KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
    };

    // Send UTF-16 keystrokes directly through Windows input injection.
    // This bypasses the system clipboard entirely, including rich-text formats.
    for unit in text.encode_utf16() {
        let mut inputs: [INPUT; 2] = unsafe { std::mem::zeroed() };
        for (index, flags) in [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP].iter().enumerate() {
            inputs[index].type_ = INPUT_KEYBOARD;
            // Select the keyboard member through winapi's generated union accessor.
            unsafe {
                *inputs[index].u.ki_mut() = KEYBDINPUT {
                    wVk: 0,
                    wScan: unit,
                    dwFlags: *flags,
                    time: 0,
                    dwExtraInfo: 0,
                };
            }
        }
        let sent = unsafe { SendInput(2, inputs.as_mut_ptr(), std::mem::size_of::<INPUT>() as i32) };
        if sent != 2 as UINT {
            return Err(format!("Windows Unicode 输入失败（已发送 {sent}/2 个按键事件）。"));
        }
    }
    Ok(())
}

fn clipboard_formats_are_text_only(formats: &[u32]) -> bool {
    // Windows may expose several interchangeable representations of the same
    // plain-text clipboard item. These are safe to snapshot/restore as text.
    // Any image, file-drop, HTML, RTF, or other registered format is rejected.
    !formats.is_empty() && formats.iter().all(|format| matches!(*format, 1 | 7 | 13 | 16))
}

fn ensure_voice_command_not_cancelled(start_epoch: u64) -> Result<(), String> {
    if !voice_command_epoch_matches(start_epoch, VOICE_COMMAND_CANCEL_EPOCH.load(Ordering::SeqCst)) {
        Err("已收到停止指令，VoicePilot 已中止后续电脑操作。请检查当前软件中已完成的部分。".into())
    } else {
        Ok(())
    }
}
static AGENT_CANCEL_REQUESTED: AtomicBool = AtomicBool::new(false);
// Serialize task start, cancellation, and teardown so a late start reset cannot erase a cancel.
static AGENT_TASK_CONTROL: Mutex<()> = Mutex::new(());

struct AgentTaskGuard;
impl Drop for AgentTaskGuard {
    fn drop(&mut self) {
        let _control = AGENT_TASK_CONTROL.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        AGENT_TASK_RUNNING.store(false, Ordering::SeqCst);
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RuntimeStatus {
    app_version: &'static str,
    mode: &'static str,
    execution_enabled: bool,
    safety_policy: &'static str,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
enum ActionKind {
    OpenApplication,
    ReadFile,
    CreateTextFile,
    ShellCommand,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ActionProposal {
    action_id: String,
    kind: ActionKind,
    description: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct PolicyDecision {
    action_id: String,
    allowed_for_review: bool,
    requires_user_confirmation: bool,
    executable: bool,
    reason: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct TaskEntry {
    id: String,
    task: String,
    created_at: i64,
    status: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlanStep {
    title: String,
    detail: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TaskPlan {
    summary: String,
    steps: Vec<PlanStep>,
}

#[derive(Debug, Deserialize)]
struct OllamaGenerateResponse {
    response: String,
}

#[derive(Debug, Deserialize)]
struct OllamaChatMessage { content: String }

#[derive(Debug, Deserialize)]
struct OllamaChatResponse { message: OllamaChatMessage }

#[derive(Debug, Deserialize)]
struct OllamaModelInfo { name: String }
#[derive(Debug, Deserialize)]
struct OllamaTagsResponse { models: Vec<OllamaModelInfo> }
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OllamaStatus { pub available: bool, pub text_model_installed: bool, pub vision_model_installed: bool, pub installed_models: Vec<String>, pub message: String }

impl OllamaStatus {
    fn with_unavailable_message(mut self, message: &str) -> Self {
        self.available = false;
        self.text_model_installed = false;
        self.vision_model_installed = false;
        self.installed_models.clear();
        self.message = message.into();
        self
    }
}

fn valid_image_payload(image_base64: &str, mime_type: &str) -> bool {
    if image_base64.is_empty() || image_base64.len() > 20 * 1024 * 1024 {
        return false;
    }
    let decoded = match BASE64.decode(image_base64) {
        Ok(bytes) if !bytes.is_empty() && bytes.len() <= 15 * 1024 * 1024 => bytes,
        _ => return false,
    };
    match mime_type {
        "image/png" => decoded.starts_with(b"\x89PNG\r\n\x1a\n"),
        "image/jpeg" => decoded.starts_with(&[0xff, 0xd8, 0xff]),
        "image/webp" => decoded.len() >= 12
            && &decoded[0..4] == b"RIFF"
            && &decoded[8..12] == b"WEBP",
        _ => false,
    }
}

fn database_path(app: &AppHandle) -> Result<PathBuf, String> {
    let mut dir = app.path().app_data_dir().map_err(|e| format!("Cannot resolve app data directory: {e}"))?;
    fs::create_dir_all(&dir).map_err(|e| format!("Cannot create app data directory: {e}"))?;
    dir.push("voicepilot.sqlite3");
    Ok(dir)
}

fn open_database(app: &AppHandle) -> Result<Connection, String> {
    let path = database_path(app)?;
    let conn = Connection::open(path).map_err(|e| format!("Cannot open local database: {e}"))?;
    conn.busy_timeout(Duration::from_secs(5)).map_err(|e| e.to_string())?;
    conn.execute_batch(include_str!("../migrations/0001_init.sql"))
        .map_err(|e| format!("Cannot initialize local database: {e}"))?;
    Ok(conn)
}

fn valid_model_name(model: &str) -> bool {
    !model.is_empty()
        && model.len() <= 80
        && model.chars().all(|c| c.is_ascii_alphanumeric() || "._:-".contains(c))
}

fn validate_plan(mut plan: TaskPlan) -> Result<TaskPlan, String> {
    plan.summary = plan.summary.trim().to_string();
    if plan.summary.is_empty() || plan.summary.chars().count() > 600 {
        return Err("The local model returned an invalid plan summary. Please try again.".into());
    }
    if plan.steps.is_empty() || plan.steps.len() > 8 {
        return Err("The local model must return between 1 and 8 planning steps. Please try again.".into());
    }
    for step in &mut plan.steps {
        step.title = step.title.trim().to_string();
        step.detail = step.detail.trim().to_string();
        if step.title.is_empty() || step.title.chars().count() > 120
            || step.detail.is_empty() || step.detail.chars().count() > 500
        {
            return Err("The local model returned a step outside the allowed limits. Please try again.".into());
        }
    }
    Ok(plan)
}

#[tauri::command]
fn get_runtime_status() -> RuntimeStatus {
    RuntimeStatus {
        app_version: env!("CARGO_PKG_VERSION"),
        mode: "local",
        execution_enabled: true,
        safety_policy: "allowlisted-voice-actions-no-shell",
    }
}

#[tauri::command]
fn has_tencent_asr_credentials() -> bool {
    tencent_asr::has_credentials()
}

#[tauri::command]
fn save_tencent_asr_credentials(secret_id: String, secret_key: String) -> Result<String, String> {
    tencent_asr::save_credentials(secret_id, secret_key)
}

#[tauri::command]
async fn recognize_speech_wav(app: AppHandle, audio_base64: String) -> Result<String, String> {
    tencent_asr::recognize(app, audio_base64).await
}

/// Evaluates a typed proposal. This command never executes operating-system actions.
#[tauri::command]
fn evaluate_action_proposal(proposal: ActionProposal) -> Result<PolicyDecision, String> {
    if proposal.action_id.trim().is_empty() || proposal.action_id.len() > 80 {
        return Err("actionId must contain 1–80 characters".into());
    }
    if proposal.description.trim().is_empty() || proposal.description.len() > 500 {
        return Err("description must contain 1–500 characters".into());
    }

    let (allowed_for_review, reason) = match proposal.kind {
        ActionKind::ShellCommand => (false, "Shell commands are prohibited by the MVP safety policy."),
        ActionKind::OpenApplication => (true, "May be reviewed in a future release; execution is disabled."),
        ActionKind::ReadFile => (true, "May be reviewed in a future release; execution is disabled."),
        ActionKind::CreateTextFile => (true, "May be reviewed in a future release; execution is disabled."),
    };

    Ok(PolicyDecision {
        action_id: proposal.action_id,
        allowed_for_review,
        requires_user_confirmation: true,
        executable: false,
        reason: reason.into(),
    })
}



fn search_is_explicitly_targeted_at_another_app(lower: &str) -> bool {
    let Some(search_index) = lower.find("搜索") else { return false; };
    ["微信", "wechat", "excel", "表格", "工作簿"]
        .iter()
        .filter_map(|term| lower.find(term))
        .any(|app_index| app_index < search_index)
}

fn is_reverse_tab_command(lower: &str) -> bool {
    matches!(lower.trim(), "上一个输入框" | "前一个输入框" | "上一个控件" | "前一个控件" | "反向切换控件")
}

fn is_browser_voice_command(lower: &str) -> bool {
    // "搜索微信联系人张三" is an explicit WeChat search even though the
    // word 微信 follows 搜索. Keep it out of the browser's generic search route.
    if parse_wechat_contact_search(lower).is_some()
        || parse_wechat_contact_switch(lower).is_some() {
        return false;
    }
    lower.contains("浏览器")
        || lower.contains("网页")
        || lower.contains("网站")
        || lower.contains("打开网址")
        || lower.contains("标签")
        || lower.contains("滚动到顶部")
        || lower.contains("滚动到底部")
        || lower.contains("回到顶部")
        || lower.contains("到页面底部")
        || lower == "刷新"
        || (lower.contains("搜索") && !search_is_explicitly_targeted_at_another_app(lower))
}

fn is_browser_tab_navigation_command(lower: &str) -> bool {
    [
        "下一个标签", "下个标签", "上一个标签", "前一个标签", "上个标签",
        "切换标签",
    ].iter().any(|phrase| lower.contains(phrase))
}

fn is_supported_browser_process(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "chrome.exe" | "msedge.exe" | "firefox.exe" | "brave.exe" |
        "opera.exe" | "vivaldi.exe" | "arc.exe"
    )
}

fn ensure_browser_foreground() -> Result<(), String> {
    match window_inspection::foreground_process_name() {
        Some(name) if is_supported_browser_process(&name) => Ok(()),
        Some(name) => Err(format!("为避免误操作，VoicePilot 检测到当前活动窗口不是支持的浏览器（{name}）。请先切换到浏览器，再重试。")),
        None => Err("VoicePilot 暂时无法确认当前活动窗口。为避免误操作，本次浏览器快捷键操作已取消。".into()),
    }
}

fn pointer_move_delta(spoken: &str) -> Option<(i32, i32)> {
    let text = spoken.to_lowercase();
    let step = if text.contains("一点") || text.contains("小幅") { 35 } else { 100 };
    if text.contains("鼠标") && (text.contains("向左") || text.contains("左移")) {
        Some((-step, 0))
    } else if text.contains("鼠标") && (text.contains("向右") || text.contains("右移")) {
        Some((step, 0))
    } else if text.contains("鼠标") && (text.contains("向上") || text.contains("上移")) {
        Some((0, -step))
    } else if text.contains("鼠标") && (text.contains("向下") || text.contains("下移")) {
        Some((0, step))
    } else {
        None
    }
}

fn scroll_direction(spoken: &str) -> Option<i32> {
    let text = spoken.to_lowercase();
    if text.contains("向上滚动") || text.contains("往上滚动")
        || text.contains("向上翻页") || text.contains("鼠标滚轮向上")
        || text.contains("滚动鼠标向上")
    {
        Some(-3)
    } else if text.contains("向下滚动") || text.contains("往下滚动")
        || text.contains("向下翻页") || text.contains("鼠标滚轮向下")
        || text.contains("滚动鼠标向下") || text == "滚动鼠标" || text == "鼠标滚轮"
    {
        Some(3)
    } else {
        None
    }
}

fn pointer_click_action(spoken: &str) -> Option<(&'static str, u8)> {
    let text = spoken.to_lowercase();
    if text.contains("双击") && (text.contains("鼠标") || text.contains("左键") || text.contains("屏幕")) {
        Some(("left", 2))
    } else if text.contains("右键") && (text.contains("鼠标") || text.contains("点击") || text.contains("单击")) {
        Some(("right", 1))
    } else if text.contains("左键") && (text.contains("鼠标") || text.contains("点击") || text.contains("单击")) {
        Some(("left", 1))
    } else {
        None
    }
}

fn spoken_control_click_target(spoken: &str) -> Option<(String, String)> {
    let mut text = spoken.trim();
    for prefix in ["请帮我", "麻烦你", "帮我", "请"] {
        if let Some(rest) = text.strip_prefix(prefix) {
            text = rest.trim_start();
            break;
        }
    }

    let marker = ["点击一下", "点击", "单击", "点一下", "按一下", "按下", "点"]
        .iter()
        .find(|marker| text.starts_with(**marker))?;
    let remainder = text[marker.len()..].trim();
    let remainder = remainder.trim_start_matches(|c: char| {
        matches!(c, '：' | ':' | ' ' | '，' | ',')
    });

    let kinds = [
        ("下拉框", "combobox"), ("下拉菜单", "combobox"),
        ("复选框", "checkbox"), ("菜单项", "menuitem"),
        ("超链接", "hyperlink"), ("链接", "hyperlink"), ("按钮", "button"),
        ("框", "edit"),
    ];
    let (suffix, kind) = kinds.iter()
        .find(|(suffix, _)| remainder.ends_with(*suffix))?;
    let query = remainder.strip_suffix(*suffix)?.trim();

    if query.is_empty() || query.chars().count() > 80
        || query.contains("然后") || query.contains("再")
        || query.starts_with("不要") || query.starts_with("别")
    {
        return None;
    }
    Some((query.to_string(), (*kind).to_string()))
}

fn split_explicit_send_suffix(message: &str) -> (&str, bool) {
    const SUFFIXES: [&str; 6] = ["然后发送", "并发送", "再发送", "立即发送", "直接发送", "发送出去"];
    // ASR often appends sentence punctuation after the send phrase. Strip it
    // only for suffix detection; preserve punctuation in ordinary message text.
    let normalized = trim_voice_trailing_punctuation(message);
    if let Some(suffix) = SUFFIXES.iter().find(|suffix| normalized.ends_with(*suffix)) {
        let body = normalized.strip_suffix(*suffix).unwrap_or(normalized)
            .trim_end_matches(|character: char| character.is_whitespace() || character == '，' || character == ',');
        (body, true)
    } else {
        (message, false)
    }
}

fn is_wechat_message_intent(lower: &str) -> bool {
    ["发消息", "发送消息", "发一条消息", "发送出去", "回复", "回消息", "继续对话", "继续回复"]
        .iter().any(|phrase| lower.contains(phrase))
}

fn parse_wechat_current_chat_message(spoken: &str) -> Option<(&str, bool)> {
    let lower = spoken.to_lowercase();
    if is_wechat_read_message_command(&lower) { return None; }
    let marker = ["继续对话", "继续回复", "发送消息", "发一条消息", "发消息", "回复消息", "回消息", "回复"]
        .iter()
        .find(|marker| lower.contains(**marker))?;
    let index = lower.find(marker)?;
    let raw = spoken[index + marker.len()..].trim()
        .trim_start_matches(|c: char| matches!(c, '：' | ':' | '，' | ',' | ' '));
    let (message, send_requested) = split_explicit_send_suffix(raw);
    if message.trim().is_empty() { None } else { Some((message.trim(), send_requested)) }
}

fn is_wechat_send_current_draft_command(lower: &str) -> bool {
    matches!(trim_voice_trailing_punctuation(lower).trim(),
        "发送" | "发送消息" | "把消息发出去" | "发出去" | "发送出去")
}

fn is_wechat_read_message_command(lower: &str) -> bool {
    ["读一下对方回复", "读取对方消息", "读一下聊天内容", "读取聊天内容",
     "对方说了什么", "读一下微信消息", "读出微信消息", "看看对方回复",
     "对方回复", "对方回消息", "收到新消息", "读消息", "读取消息", "查看聊天消息"]
        .iter().any(|phrase| lower.contains(phrase))
}

fn is_wechat_followup_prompt(lower: &str) -> bool {
    ["继续对话", "继续回复", "我要回复", "回复一下", "回复", "回消息", "发消息"]
        .iter().any(|phrase| trim_voice_trailing_punctuation(lower).trim() == *phrase)
}

fn is_wechat_contact_change_prompt(lower: &str) -> bool {
    let normalized = trim_voice_trailing_punctuation(lower).trim();
    ["换人", "换个人", "换一个人", "换个联系人", "换一个联系人", "换个好友", "换一个好友"]
        .iter().any(|phrase| normalized == *phrase
            || normalized.strip_prefix(*phrase).is_some_and(|rest| rest.starts_with("继续")))
}

fn parse_wechat_named_recipient(spoken: &str) -> Option<&str> {
    let message_start = ["发送消息", "发一条消息", "发消息"]
        .iter()
        .filter_map(|marker| spoken.find(marker))
        .min()?;
    let before_message = &spoken[..message_start];
    let give_index = before_message.rfind("给")?;
    let name = before_message[give_index + "给".len()..]
        .trim()
        .trim_start_matches("微信")
        .trim_start_matches("联系人")
        .trim_start_matches("好友")
        .trim();
    if name.is_empty() || name.chars().count() > 40
        || ["我", "你", "他", "她", "它", "对方", "当前联系人", "这个人", "大家", "我们", "你们"]
            .contains(&name) {
        None
    } else {
        Some(name)
    }
}

fn parse_wechat_contact_switch(spoken: &str) -> Option<&str> {
    const PREFIXES: [&str; 4] = ["微信切换到", "切换到微信联系人", "切换到联系人", "切换到好友"];
    let trimmed = spoken.trim();
    let normalized = trimmed.to_lowercase();
    if is_browser_tab_navigation_command(&normalized) {
        return None;
    }
    let prefix = PREFIXES.iter()
        .find(|prefix| trimmed.starts_with(**prefix))
        .copied()
        .or_else(|| trimmed.starts_with("切换到").then_some("切换到"))?;
    let query = trimmed[prefix.len()..].trim()
        .trim_end_matches("的聊天")
        .trim_end_matches("聊天")
        .trim_matches(|c: char| matches!(c, '。' | '！' | '？' | '，' | ',' | '!' | '?'));
    let lower_query = query.to_lowercase();
    if query.is_empty() || query.chars().count() > 80
        || ["微信", "wechat", "浏览器", "browser", "chrome", "谷歌浏览器",
            "edge", "excel", "word", "powerpoint", "outlook", "notepad",
            "记事本", "计算器", "画图", "文件资源管理器"]
            .contains(&lower_query.as_str()) {
        None
    } else {
        Some(query)
    }
}

fn excel_sheet_navigation_direction(spoken: &str) -> Option<bool> {
    let lower = spoken.to_lowercase();
    // A sheet-name phrase inside an unrelated instruction (for example,
    // "Excel录入下一个工作表") is not a navigation command.
    if ["录入", "输入", "填写", "保存", "删除", "重命名", "查找"]
        .iter().any(|verb| lower.contains(verb))
    {
        return None;
    }
    let next = [
        "切换到下一个工作表", "切换到下一工作表", "下一个工作表",
        "下一张工作表", "后一个工作表", "下一个sheet", "下一张sheet",
    ];
    let previous = [
        "切换到上一个工作表", "切换到上一工作表", "上一个工作表",
        "上一张工作表", "前一个工作表", "上一个sheet", "上一张sheet",
    ];
    if next.iter().any(|phrase| lower.contains(phrase)) {
        Some(true)
    } else if previous.iter().any(|phrase| lower.contains(phrase)) {
        Some(false)
    } else {
        None
    }
}

fn parse_excel_row_values(data: &str) -> Result<Vec<String>, String> {
    // Reject multi-line input before trimming fields, which would otherwise hide
    // leading or trailing line breaks at a column boundary.
    if data.chars().any(|c| c == '\n' || c == '\r') {
        return Err("Excel 单元格内容不能包含换行符；请分行录入。".into());
    }
    // Ignore punctuation used to separate the command prefix from its first value.
    let data = data.trim_start_matches(|c: char| {
        matches!(c, '，' | ',' | '、' | ';' | '；' | ':' | '：' | ' ')
    });
    let values: Vec<String> = data
        .split(|c| matches!(c, '，' | ',' | '、' | ';' | '；'))
        .map(|value| value.trim().to_string())
        .collect();
    if values.is_empty() || values.iter().all(String::is_empty) {
        return Err("没有识别到要写入 Excel 的数据。".into());
    }
    if values.len() > 50 {
        return Err("一次最多录入 50 列，请拆分后再说。".into());
    }
    if values.iter().any(|value| value.chars().count() > 1998) {
        return Err("单个 Excel 字段不能超过 1998 个字符。".into());
    }
    if values.iter().any(|value| value.chars().any(|c| c == '\n' || c == '\r')) {
        return Err("Excel 单元格内容不能包含换行符；请分行录入。".into());
    }
    Ok(values)
}

fn trim_voice_trailing_punctuation(value: &str) -> &str {
    value.trim().trim_end_matches(|character: char| {
        matches!(character, '。' | '！' | '？' | '，' | ',' | '!' | '?' | '；' | ';' | '、')
    }).trim()
}

fn parse_wechat_contact_search(spoken: &str) -> Option<&str> {
    const PREFIXES: [&str; 19] = [
        "搜索微信联系人", "搜索微信好友", "微信搜索联系人", "微信搜索好友",
        "在微信里搜索", "在微信中搜索", "在微信搜索",
        "微信里搜索", "微信中搜索", "微信搜索", "搜索联系人", "搜索好友",
        "在微信里查找", "在微信中查找", "在微信找", "微信里查找",
        "微信中查找", "微信查找", "微信找联系人",
    ];
    let trimmed = spoken.trim();
    let (index, prefix) = PREFIXES.iter()
        .find_map(|prefix| trimmed.find(prefix).map(|index| (index, *prefix)))?;
    let query = trimmed[index + prefix.len()..]
        .trim()
        .trim_start_matches(|c: char| matches!(c, '：' | ':' | '，' | ',' | '、' | ' '))
        .trim_end_matches(|c: char| matches!(c, '。' | '！' | '？' | '，' | ',' | '!' | '?' | '；' | ';'));
    let query = query.strip_prefix("联系人")
        .or_else(|| query.strip_prefix("好友"))
        .unwrap_or(query)
        .trim_start_matches(|c: char| matches!(c, '：' | ':' | '，' | ',' | '、' | ' '))
        .trim_end_matches("联系人")
        .trim_end_matches("好友")
        .trim_end_matches(|c: char| matches!(c, '。' | '！' | '？' | '，' | ',' | '!' | '?' | '；' | ';'))
        .trim();
    if query.is_empty() || query.chars().count() > 80
        || query.contains("然后") || query.contains("再")
        || query.starts_with("不要") || query.starts_with("别")
    {
        return None;
    }
    Some(query)
}

fn spoken_safe_button_click_query(spoken: &str) -> Option<&str> {
    let mut text = spoken.trim();
    for prefix in ["请帮我", "麻烦你", "帮我", "请"] {
        if let Some(rest) = text.strip_prefix(prefix) {
            text = rest.trim_start();
            break;
        }
    }
    let marker = ["点击一下", "点击", "单击", "点一下", "按一下", "按下", "点"]
        .iter()
        .find(|marker| text.starts_with(**marker))?;
    let query = text[marker.len()..].trim()
        .trim_start_matches(|character: char| character == '：' || character == ':' || character == ' ' || character == '，' || character == ',');
    let query = query.strip_suffix("按钮").unwrap_or(query).trim();
    if query.is_empty() || query.chars().count() > 80
        || query.contains("然后") || query.contains("再")
        || query.starts_with("不要") || query.starts_with("别")
    {
        return None;
    }
    Some(query)
}

fn complete_wechat_contact_search(process_id: u32, query: &str) -> Result<String, String> {
    use std::{thread, time::Duration};
    if window_inspection::foreground_process_id() != Some(process_id)
        || !window_inspection::foreground_process_name().as_deref().is_some_and(is_wechat_process_name) {
        return Err("微信活动窗口已变化，未继续打开联系人。".into());
    }
    thread::sleep(Duration::from_millis(650));
    let mut opened_by_search = window_inspection::foreground_window_title()
        .is_some_and(|title| window_inspection::window_title_identifies_contact(&title, query));
    let open_result = if opened_by_search {
        "微信搜索回车后已进入目标联系人窗口。".to_string()
    } else {
        let result = match ui_automation::open_unique_wechat_contact_result(process_id, query.to_string()) {
            Ok(result) => result,
            Err(uia_error) if uia_error.contains("没有找到符合名称的控件")
                || uia_error.contains("没有找到")
                || uia_error.contains("没有通过 UI Automation 暴露可访问的联系人搜索结果") => {
                // WeChat's Qt search-results list is absent from this build's UIA
                // tree. After the search has already been submitted, use the
                // app's own keyboard navigation to select the first result.
                // This is deliberately limited to the "no accessible result"
                // case; ambiguous UIA matches remain a hard stop.
                if window_inspection::foreground_process_id() != Some(process_id)
                    || !window_inspection::foreground_gui_focus_matches_process(process_id)
                    || !window_inspection::foreground_gui_caret_is_in_search_field(process_id) {
                    return Err(format!("微信没有通过 UI Automation 暴露联系人搜索结果（{uia_error}），且无法确认键盘光标仍位于微信顶部搜索区域；未尝试方向键，避免误选聊天内容。"));
                }
                use enigo::{Enigo, Key, Keyboard, Settings, Direction};
                let mut keyboard = Enigo::new(&Settings::default())
                    .map_err(|error| format!("微信搜索结果不可访问，且无法初始化键盘导航：{error}"))?;
                keyboard.key(Key::Down, Direction::Click)
                    .map_err(|error| format!("无法将微信搜索结果焦点移至第一条：{error}"))?;
                thread::sleep(Duration::from_millis(180));
                if window_inspection::foreground_process_id() != Some(process_id)
                    || !window_inspection::foreground_gui_focus_matches_process(process_id) {
                    return Err("微信搜索结果键盘焦点发生变化，未打开联系人。".into());
                }
                keyboard.key(Key::Return, Direction::Click)
                    .map_err(|error| format!("已选择微信搜索结果，但打开联系人失败：{error}"))?;
                thread::sleep(Duration::from_millis(550));
                let title = window_inspection::foreground_window_title().unwrap_or_default();
                if window_inspection::foreground_process_id() != Some(process_id)
                    || !window_inspection::window_title_identifies_contact(&title, query) {
                    return Err(format!("微信搜索结果没有通过 UI Automation 暴露；已尝试键盘打开第一条结果，但窗口标题“{title}”无法确认是“{query}”，因此没有继续输入。"));
                }
                "微信未暴露可访问的搜索结果控件；已通过键盘导航打开结果，并根据聊天窗口标题核验联系人名称。".to_string()
            }
            Err(error) => return Err(error),
        };
        thread::sleep(Duration::from_millis(500));
        if window_inspection::foreground_process_id() != Some(process_id)
            || !window_inspection::foreground_process_name().as_deref().is_some_and(is_wechat_process_name) {
            return Err("打开搜索结果后微信不再是前台窗口；没有继续定位消息输入框。".into());
        }
        let title = window_inspection::foreground_window_title().unwrap_or_default();
        if !window_inspection::window_title_identifies_contact(&title, query) {
            return Err(format!("已调用联系人“{query}”的搜索结果，但当前微信窗口标题“{title}”无法确认联系人身份；没有继续输入。"));
        }
        opened_by_search = true;
        result
    };
    if !opened_by_search {
        return Err("无法确认已进入目标联系人聊天窗口。".into());
    }
    let focus_result = match ui_automation::focus_unique_wechat_chat_composer(process_id) {
        Ok(result) => result,
        Err(uia_error) => {
            // Some WeChat Qt builds expose only the root window through UIA.
            // Use a bounded lower-right click only after the chat title is verified,
            // and accept it only when Windows reports a real caret in the composer region.
            let focused = ui_automation::focused_control_summary()
                .map_err(|_| format!("已进入联系人聊天窗口，但 UI Automation 无法定位消息输入框：{uia_error}"))?;
            if !ui_automation::is_wechat_qt_root_window(&focused)
                || focused.process_id != process_id
                || !focused.has_keyboard_focus
                || !window_inspection::foreground_gui_focus_matches_process(process_id) {
                return Err(format!("已进入联系人聊天窗口，但未能自动将光标定位到消息输入框：{uia_error}"));
            }
            use enigo::{Button, Coordinate, Direction, Enigo, Mouse, Settings};
            let (left, top, right, bottom) = window_inspection::foreground_window_rect()
                .ok_or_else(|| "无法读取微信窗口尺寸，未尝试坐标定位消息输入框。".to_string())?;
            let width = right - left;
            let height = bottom - top;
            if width < 500 || height < 400 {
                return Err("微信窗口尺寸过小，无法安全定位聊天输入框；请先放大微信窗口。".into());
            }
            let x = left + width * 70 / 100;
            let y = top + height * 87 / 100;
            let mut mouse = Enigo::new(&Settings::default())
                .map_err(|error| format!("无法初始化微信输入框定位操作：{error}"))?;
            mouse.move_mouse(x, y, Coordinate::Abs)
                .map_err(|error| format!("无法移动到微信聊天输入区域：{error}"))?;
            mouse.button(Button::Left, Direction::Click)
                .map_err(|error| format!("无法点击微信聊天输入区域：{error}"))?;
            thread::sleep(Duration::from_millis(120));
            if window_inspection::foreground_process_id() != Some(process_id)
                || !window_inspection::foreground_gui_focus_matches_process(process_id)
                || !window_inspection::foreground_gui_caret_is_in_chat_composer(process_id) {
                return Err("已尝试点击微信底部消息输入区域，但 Windows 未确认输入光标位于聊天编辑区；为避免把文字输入到错误位置，本次没有继续。".into());
            }
            "已通过微信 Qt 窗口的受限备用定位点击消息输入框，并确认 Windows 光标位于底部聊天编辑区。".to_string()
        }
    };
    let title = window_inspection::foreground_window_title().unwrap_or_default();
    if window_inspection::foreground_process_id() != Some(process_id)
        || !window_inspection::window_title_identifies_contact(&title, query) {
        return Err("消息输入框聚焦后，无法再次确认当前聊天仍是目标联系人；请检查微信窗口。".into());
    }
    Ok(format!("{open_result} {focus_result} 现在可以直接说“回复：消息内容”。"))
}

fn is_wechat_process_name(name: &str) -> bool {
    matches!(name.to_ascii_lowercase().as_str(),
        "wechat.exe" | "weixin.exe" | "wechatappex.exe" | "wechatapp.exe")
}

fn is_excel_process_name(name: &str) -> bool {
    name.eq_ignore_ascii_case("excel.exe")
}

fn is_supported_edit_control_type(control_type: &str) -> bool {
    let kind = control_type.to_lowercase();
    kind.contains("edit") || kind.contains("编辑") || kind.contains("文本框")
}

#[cfg(target_os = "windows")]
fn wait_for_wechat_search_focus(expected_process_id: u32) -> Result<ui_automation::ControlSummary, String> {
    use std::{thread, time::Duration};

    let mut last_window_focus = None;
    let mut last_search_error = None;
    for attempt in 0..4 {
        let focus = ui_automation::focused_control_summary()?;
        let process_name = window_inspection::process_name_for_id(focus.process_id);
        if focus.process_id == expected_process_id
            && is_wechat_process_name(&process_name)
            && focus.is_enabled && !focus.is_offscreen
            && focus.has_keyboard_focus && !focus.is_password
            && ui_automation::is_wechat_search_control_summary(&focus) {
            return Ok(focus);
        }

        // Certain WeChat Qt builds expose no child edit control at all: both
        // UIA and Win32 report the Qt top-level window as the keyboard target.
        // Accept this narrow context only immediately after this command sent
        // Ctrl+F, and only while the same WeChat process remains foregrounded.
        // The caller uses direct Windows Unicode keyboard input (not clipboard
        // mutation) and never opens a contact automatically on this unreadable path.
        if focus.process_id == expected_process_id
            && is_wechat_process_name(&process_name)
            && ui_automation::is_wechat_qt_search_context(&focus)
            && window_inspection::foreground_process_id() == Some(expected_process_id)
            && window_inspection::foreground_gui_focus_matches_process(expected_process_id) {
            return Ok(focus);
        }

        // If Qt exposes a child search control, enumerate and focus the unique
        // accessible search edit rather than treating an arbitrary root as editable.
        last_window_focus = Some(focus);
        match ui_automation::focus_wechat_search_control(expected_process_id) {
            Ok(search_control) => return Ok(search_control),
            Err(error) => last_search_error = Some(error),
        }
        if attempt < 3 {
            thread::sleep(Duration::from_millis(150));
        }
    }

    let focus = last_window_focus.ok_or_else(|| "无法读取微信搜索框焦点。".to_string())?;
    let process_name = window_inspection::process_name_for_id(focus.process_id);
    Err(format!(
        "未能定位并聚焦微信搜索输入框。当前 UIA 焦点仍是名称“{}”、类型“{}”、Class“{}”（进程“{}”，键盘焦点={}）；搜索控件枚举结果：{}",
        focus.name, focus.control_type, focus.class_name, process_name,
        focus.has_keyboard_focus,
        format!("{}；{}", last_search_error.unwrap_or_else(|| "没有发现可唯一确认的搜索输入控件。".to_string()),
            window_inspection::foreground_gui_focus_diagnostic())
    ))
}

fn is_supported_text_control_type(control_type: &str) -> bool {
    let kind = control_type.to_lowercase();
    kind.contains("edit") || kind.contains("编辑")
        || kind.contains("document") || kind.contains("文档")
}

fn is_supported_excel_cell_focus(control_type: &str, name: &str) -> bool {
    let kind = control_type.to_lowercase();
    let name = name.trim();
    let is_cell = kind.contains("dataitem") || kind.contains("data item")
        || kind.contains("cell") || kind.contains("单元格") || kind.contains("数据项");
    is_cell && !name.is_empty() && name.chars().count() <= 80
}

/// Keep blocking Windows UI automation off Tauri's IPC thread so Stop remains responsive.
#[tauri::command]
async fn execute_voice_command(transcript: String) -> Result<String, String> {
    let cancel_epoch = VOICE_COMMAND_CANCEL_EPOCH.load(Ordering::SeqCst);
    tauri::async_runtime::spawn_blocking(move || {
        execute_voice_command_blocking(transcript, cancel_epoch)
    })
    .await
    .map_err(|error| format!("Desktop command worker failed: {error}"))?
}

/// Voice-first actions for the three priority workflows. Never executes shell commands.
fn execute_voice_command_blocking(transcript: String, cancel_epoch: u64) -> Result<String, String> {
    ensure_voice_command_not_cancelled(cancel_epoch)?;
    let spoken = transcript.trim();
    if contains_multiple_app_groups(spoken) {
        return Err("目前还不能安全地连续操作多个软件。本次跨应用任务没有执行，请先分别说出每个软件中的单独操作。".into());
    }
    if spoken.is_empty() || spoken.chars().count() > 2000 {
        return Err("请说一个简短的操作指令（最多 2000 个字符）。".into());
    }
    let lower = spoken.to_lowercase();

    #[cfg(target_os = "windows")]
    {
        use enigo::{Axis, Button, Coordinate, Direction, Enigo, Key, Keyboard, Mouse, Settings};
        use std::{thread, time::Duration};

        // Switch to a desktop window unless this is a contact switch inside
        // the already-foregrounded WeChat conversation.
        let wechat_is_foreground_for_routing = window_inspection::foreground_process_name()
            .as_deref().is_some_and(is_wechat_process_name);
        let switch_marker = ["切换到", "切到", "激活窗口"]
            .iter()
            .find_map(|marker| spoken.find(marker).map(|index| (index, *marker)));
        if let Some((index, marker)) = switch_marker {
            let target = spoken[index + marker.len()..]
                .trim()
                .trim_end_matches("窗口")
                .trim();
            if target.is_empty() {
                return Err("请说出要切换到的软件或窗口名称，例如：切换到微信。".into());
            }
            // "切换到下一个标签" is browser navigation, not a request to
            // activate a desktop window whose title happens to contain that phrase.
            if !is_browser_tab_navigation_command(&lower)
                && !((wechat_is_foreground_for_routing || lower.contains("微信") || lower.contains("wechat"))
                    && parse_wechat_contact_switch(spoken).is_some()) {
                return window_inspection::manage_window("activate", Some(target));
            }
        }

        // Common window controls are available for any foreground app.
        let window_action = if lower.contains("关闭当前窗口") || lower == "关闭窗口"
            || lower == "关闭当前应用" || lower == "关闭当前软件" {
            Some(("close", "关闭"))
        } else if lower.contains("最大化") {
            Some(("maximize", "最大化"))
        } else if lower.contains("最小化") {
            Some(("minimize", "最小化"))
        } else if lower.contains("还原当前窗口") {
            Some(("restore", "还原当前窗口"))
        } else if lower.contains("还原窗口") {
            Some(("restore", "还原窗口"))
        } else if lower.contains("恢复窗口") {
            Some(("restore", "恢复窗口"))
        } else {
            None
        };
        if let Some((action, marker)) = window_action {
            let index = spoken.find(marker).unwrap_or(0);
            let before = spoken[..index].trim()
                .trim_start_matches("请")
                .trim_start_matches("把")
                .trim();
            let after = spoken[index + marker.len()..].trim();
            let candidate = if !before.is_empty() { before } else { after };
            let candidate = candidate
                .trim_start_matches("当前")
                .trim_end_matches("窗口")
                .trim_end_matches("软件")
                .trim_end_matches("应用")
                .trim_end_matches("程序")
                .trim();
            let target = if candidate.is_empty() || candidate == "当前" { None } else { Some(candidate) };
            return window_inspection::manage_window(action, target);
        }

        if let Some((query, control_type)) = spoken_control_click_target(spoken) {
            let process_id = window_inspection::foreground_process_id()
                .ok_or_else(|| "无法确认当前活动窗口，请先切换到目标应用。".to_string())?;
            let outcome = ui_automation::click_named_control(process_id, query, control_type)?;
            return Ok(outcome);
        }

        if (lower.contains("查找") && (lower.contains("控件") || lower.contains("按钮") || lower.contains("链接")))
            || lower.contains("找一下") || lower.contains("找按钮") || lower.contains("找链接")
        {
            let is_link_search = lower.contains("查找链接") || lower.contains("找链接")
                || lower.contains("查找网页链接") || lower.contains("查找超链接");
            let query = ["查找网页链接", "查找超链接", "查找链接", "找链接", "查找控件", "查找按钮", "找按钮", "找一下", "查找"]
                .iter()
                .find_map(|marker| spoken.find(marker).map(|index| spoken[index + marker.len()..].trim()))
                .unwrap_or("")
                .trim_matches(|character: char| character == '：' || character == ':' || character == ' ' || character == '，' || character == ',');
            let query = query
                .strip_prefix("名称为")
                .or_else(|| query.strip_prefix("名字叫"))
                .unwrap_or(query)
                .trim();
            let query = query.strip_suffix("网页链接")
                .or_else(|| query.strip_suffix("超链接"))
                .or_else(|| query.strip_suffix("链接"))
                .or_else(|| query.strip_suffix("按钮"))
                .or_else(|| query.strip_suffix("控件"))
                .unwrap_or(query).trim();
            if query.is_empty() {
                return Err("请说出要查找的控件名称，例如：查找保存按钮。".into());
            }
            let process_id = window_inspection::foreground_process_id()
                .ok_or_else(|| "无法确认当前活动窗口，请先切换到要查找的应用。".to_string())?;
            if is_link_search {
                ensure_browser_foreground()?;
            }
            let controls = if is_link_search {
                ui_automation::find_named_hyperlinks(process_id, query.to_string())?
            } else {
                ui_automation::find_named_controls(process_id, query.to_string())?
            };
            if controls.is_empty() {
                return Ok(format!("在当前应用中没有找到名称包含“{query}”的可见且可用控件。"));
            }
            let descriptions = controls.iter().enumerate().map(|(index, control)| {
                format!("{}. {}（{}，控件标识：{}）",
                    index + 1,
                    if control.name.is_empty() { "未命名控件" } else { &control.name },
                    if control.control_type.is_empty() { "未知类型" } else { &control.control_type },
                    if control.automation_id.is_empty() { "无" } else { &control.automation_id })
            }).collect::<Vec<_>>();
            if is_link_search {
                return Ok(format!(
                    "找到 {} 个候选网页链接：{}。目前只完成目标定位，不会自动点击；请确认链接名称后说“点击链接名称”。",
                    controls.len(),
                    descriptions.join("；")
                ));
            }
            return Ok(format!(
                "找到 {} 个候选控件：{}。目前只完成目标定位，不会自动点击；请先确认具体目标。",
                controls.len(),
                descriptions.join("；")
            ));
        }

        if lower.contains("当前焦点控件") || lower.contains("当前输入框") || lower.contains("光标在哪") {
            let context = ui_automation::inspect_focused_control()?;
            let control = context.focused;
            return Ok(format!(
                "当前焦点控件：{}；类型：{}；所属进程 ID：{}；控件标识：{}；可用：{}；当前获得键盘焦点：{}。同一应用中还识别到 {} 个可见控件。",
                if control.name.is_empty() { "未命名控件" } else { &control.name },
                if control.control_type.is_empty() { "未知" } else { &control.control_type },
                control.process_id,
                if control.automation_id.is_empty() { "无" } else { &control.automation_id },
                if control.is_enabled { "是" } else { "否" },
                if control.has_keyboard_focus { "是" } else { "否" },
                context.visible_controls.len()
            ));
        }

        if lower.contains("读取屏幕") || lower.contains("读一下屏幕")
            || lower.contains("屏幕上有什么") || lower.contains("当前页面内容")
            || lower.contains("读取当前页面") || lower.contains("看看当前页面")
            || lower.contains("页面上有什么") || lower.contains("读出当前窗口")
        {
            let expected_process_id = window_inspection::foreground_process_id()
                .ok_or_else(|| "无法确认当前活动窗口，请先切换到要读取的应用。".to_string())?;
            let context = ui_automation::inspect_focused_control()?;
            if window_inspection::foreground_process_id() != Some(expected_process_id)
                || context.focused.process_id != expected_process_id
            {
                return Err("读取过程中活动窗口发生变化，本次没有返回屏幕内容。".into());
            }
            let descriptions = context.visible_controls.iter()
                .filter(|control| control.process_id == expected_process_id
                    && !control.is_offscreen && !control.is_password && !control.name.trim().is_empty())
                .take(25)
                .map(|control| format!("{}（{}）",
                    control.name.chars().take(120).collect::<String>(),
                    if control.control_type.is_empty() { "控件" } else { &control.control_type }))
                .collect::<Vec<_>>();
            if descriptions.is_empty() {
                return Ok("当前应用没有通过 Windows 辅助功能接口提供可读取的屏幕文字。可以尝试让目标窗口处于前台，或使用截图加本地 OCR。".into());
            }
            let result = descriptions.join("；");
            if window_inspection::foreground_process_id() != Some(expected_process_id) {
                return Err("读取完成前活动窗口发生变化，本次结果已丢弃。".into());
            }
            return Ok(format!(
                "当前活动应用可读取到以下屏幕文字和控件名称（最多显示 25 项）：{result}。说明：这里只读取应用公开给 Windows 辅助功能接口的名称，不读取输入框内容、密码或屏幕截图；网页和复杂画布可能无法完整读取。"
            ));
        }

        if lower.contains("当前窗口") || lower.contains("当前打开的软件")
            || lower.contains("打开了哪些窗口") || lower.contains("看看窗口")
        {
            let windows = window_inspection::list_visible_windows();
            if windows.is_empty() {
                return Ok("暂时没有识别到带标题的应用窗口。".into());
            }
            let active = windows.iter().find(|window| window.is_foreground)
                .map(|window| format!("{}（{}）", window.title, window.process_name))
                .unwrap_or_else(|| "未识别".into());
            let others = windows.iter().filter(|window| !window.is_foreground)
                .take(8).map(|window| format!("{}（{}）", window.title, window.process_name)).collect::<Vec<_>>();
            let mut message = format!("当前活动窗口是：{active}。");
            if !others.is_empty() {
                message.push_str(&format!("另外还打开了：{}。", others.join("；")));
            }
            return Ok(message);
        }

        let mut enigo = Enigo::new(&Settings::default())
            .map_err(|e| format!("键盘控制初始化失败：{e}"))?;

        // Explicit clicks apply only at the current pointer location. The user must first position it.
        if let Some((button, count)) = pointer_click_action(&lower) {
            let target = if button == "right" { Button::Right } else { Button::Left };
            for click_index in 0..count {
                ensure_voice_command_not_cancelled(cancel_epoch)?;
                enigo.button(target, Direction::Click)
                    .map_err(|e| format!("鼠标点击失败：{e}"))?;
                if click_index + 1 < count {
                    thread::sleep(Duration::from_millis(120));
                }
            }
            return Ok(match (button, count) {
                ("right", _) => "已在当前鼠标位置执行右键点击。".into(),
                (_, 2) => "已在当前鼠标位置执行双击。".into(),
                _ => "已在当前鼠标位置执行左键点击。".into(),
            });
        }

        // Voice-controlled pointer movement: relative movement only; no blind clicking.
        if let Some((dx, dy)) = pointer_move_delta(&lower) {
            enigo.move_mouse(dx, dy, Coordinate::Rel)
                .map_err(|e| format!("鼠标移动失败：{e}"))?;
            return Ok("已按你的语音指令移动鼠标指针。".into());
        }
        if let Some(amount) = scroll_direction(&lower) {
            enigo.scroll(amount, Axis::Vertical)
                .map_err(|e| format!("鼠标滚动失败：{e}"))?;
            return Ok(if amount < 0 { "已向上滚动。" } else { "已向下滚动。" }.into());
        }

        fn shortcut(enigo: &mut Enigo, key: Key) -> Result<(), String> {
            enigo.key(Key::Control, Direction::Press).map_err(|e| e.to_string())?;
            let result = enigo.key(key, Direction::Click).map_err(|e| e.to_string());
            let release = enigo.key(Key::Control, Direction::Release).map_err(|e| e.to_string());
            result?;
            release?;
            Ok(())
        }

        // Everyday editing shortcuts operate only on the current foreground app.
        let common_shortcut = if lower == "全选" || lower.contains("全部选中") {
            Some((Key::A, "已全选当前内容。"))
        } else if lower == "复制" || lower.contains("复制选中内容") {
            Some((Key::C, "已复制当前选中内容。"))
        } else if lower == "粘贴" || lower.contains("粘贴内容") {
            Some((Key::V, "已执行粘贴。"))
        } else if lower == "撤销" || lower.contains("撤销上一步") {
            Some((Key::Z, "已执行撤销。"))
        } else if lower == "重做" || lower.contains("恢复上一步") {
            Some((Key::Y, "已执行重做。"))
        } else if lower == "查找" || lower == "查找内容" {
            Some((Key::F, "已打开当前应用的查找功能。"))
        } else if (lower == "剪切" || lower.contains("剪切选中内容"))
            && !lower.contains("不要剪切") && !lower.contains("别剪切") {
            Some((Key::X, "已剪切当前选中内容。"))
        } else if lower.contains("保存")
            && !lower.contains("不要保存") && !lower.contains("别保存")
            && !lower.contains("不需要保存") && !lower.contains("不必保存") {
            Some((Key::S, "已向当前应用发送保存快捷键。"))
        } else {
            None
        };
        if let Some((key, message)) = common_shortcut {
            let expected_pid = window_inspection::foreground_process_id()
                .ok_or_else(|| "无法确认当前活动窗口。为避免把快捷键发送到桌面或错误位置，本次操作已取消。".to_string())?;
            ensure_voice_command_not_cancelled(cancel_epoch)?;
            shortcut(&mut enigo, key)?;
            ensure_voice_command_not_cancelled(cancel_epoch)?;
            if window_inspection::foreground_process_id() != Some(expected_pid) {
                return Err("快捷键已发出，但活动窗口随后发生变化；请检查当前应用状态。".into());
            }
            return Ok(message.into());
        }

        // Reverse form navigation uses Shift+Tab, guarded by the same foreground identity checks.
        if is_reverse_tab_command(&lower) {
            let expected_pid = window_inspection::foreground_process_id()
                .ok_or_else(|| "无法确认当前活动窗口，本次按键已取消。".to_string())?;
            let expected_name = window_inspection::foreground_process_name()
                .ok_or_else(|| "无法确认当前活动应用，本次按键已取消。".to_string())?;
            if window_inspection::foreground_process_id() != Some(expected_pid)
                || window_inspection::foreground_process_name().as_deref() != Some(expected_name.as_str())
            {
                return Err("活动窗口发生变化，本次按键已取消。".into());
            }
            enigo.key(Key::Shift, Direction::Press).map_err(|e| e.to_string())?;
            let tab_result = enigo.key(Key::Tab, Direction::Click).map_err(|e| e.to_string());
            let shift_release = enigo.key(Key::Shift, Direction::Release).map_err(|e| e.to_string());
            tab_result?;
            shift_release?;
            if window_inspection::foreground_process_id() != Some(expected_pid)
                || window_inspection::foreground_process_name().as_deref() != Some(expected_name.as_str())
            {
                return Err("按键已发出，但活动窗口随后发生变化；请检查当前应用状态。".into());
            }
            return Ok("已切换到上一个输入框或控件。".into());
        }

        // Direct spoken keyboard keys: useful for hands-free navigation and form completion.
        // Bind each keypress to the exact foreground process observed before execution.
        let direct_key = if lower == "回车" || lower == "按回车" || lower == "按下回车" {
            Some((Key::Return, "已按下回车键。"))
        } else if lower == "制表键" || lower == "按 tab" || lower == "下一个输入框" {
            Some((Key::Tab, "已切换到下一个控件。"))
        } else if lower == "按 esc" || lower == "按 escape" || lower == "按退出键" {
            Some((Key::Escape, "已按下退出键。"))
        } else if lower == "退格" || lower == "删除前一个字符" {
            Some((Key::Backspace, "已删除光标前一个字符。"))
        } else if lower == "删除键" || lower == "删除光标后字符" {
            Some((Key::Delete, "已删除光标后的字符。"))
        } else {
            None
        };
        if let Some((key, message)) = direct_key {
            let expected_pid = window_inspection::foreground_process_id()
                .ok_or_else(|| "无法确认当前活动窗口，本次按键已取消。".to_string())?;
            let expected_name = window_inspection::foreground_process_name()
                .ok_or_else(|| "无法确认当前活动应用，本次按键已取消。".to_string())?;
            if window_inspection::foreground_process_id() != Some(expected_pid)
                || window_inspection::foreground_process_name().as_deref() != Some(expected_name.as_str())
            {
                return Err("活动窗口发生变化，本次按键已取消。".into());
            }
            enigo.key(key, Direction::Click).map_err(|e| format!("按键执行失败：{e}"))?;
            if window_inspection::foreground_process_id() != Some(expected_pid)
                || window_inspection::foreground_process_name().as_deref() != Some(expected_name.as_str())
            {
                return Err("按键已发出，但活动窗口随后发生变化；请检查当前应用状态。".into());
            }
            return Ok(message.into());
        }

        fn wait_for_foreground_process(allowed: &[&str], app_label: &str) -> Result<(), String> {
            for _ in 0..24 {
                if let Some(name) = window_inspection::foreground_process_name() {
                    if allowed.iter().any(|candidate| name.eq_ignore_ascii_case(candidate)) {
                        return Ok(());
                    }
                }
                thread::sleep(Duration::from_millis(250));
            }
            Err(format!("为避免把内容输入到错误的软件，VoicePilot 未能确认 {app_label} 已处于前台，因此没有输入任何内容。请先手动切换到 {app_label} 后重试。"))
        }

        // Browser: open a URL or search phrase without asking the user to type it.
        if is_browser_voice_command(&lower) {
            if lower.contains("新建标签") || lower.contains("新标签") {
                ensure_browser_foreground()?;
                shortcut(&mut enigo, Key::T)?;
                return Ok("已新建浏览器标签页。".into());
            }
            if lower.contains("关闭标签") {
                ensure_browser_foreground()?;
                shortcut(&mut enigo, Key::W)?;
                return Ok("已关闭当前标签页。".into());
            }
            if lower.contains("上一个标签") || lower.contains("前一个标签") || lower.contains("上个标签") {
                ensure_browser_foreground()?;
                enigo.key(Key::Control, Direction::Press).map_err(|e| e.to_string())?;
                let shift_result = enigo.key(Key::Shift, Direction::Press).map_err(|e| e.to_string());
                if let Err(error) = shift_result {
                    let _ = enigo.key(Key::Control, Direction::Release);
                    return Err(error);
                }
                let tab_result = enigo.key(Key::Tab, Direction::Click).map_err(|e| e.to_string());
                let shift_release = enigo.key(Key::Shift, Direction::Release).map_err(|e| e.to_string());
                let control_release = enigo.key(Key::Control, Direction::Release).map_err(|e| e.to_string());
                tab_result?;
                shift_release?;
                control_release?;
                return Ok("已切换到上一个标签页。".into());
            }
            if lower.contains("下一个标签") || lower.contains("切换标签") {
                ensure_browser_foreground()?;
                enigo.key(Key::Control, Direction::Press).map_err(|e| e.to_string())?;
                let tab_result = enigo.key(Key::Tab, Direction::Click).map_err(|e| e.to_string());
                let control_release = enigo.key(Key::Control, Direction::Release).map_err(|e| e.to_string());
                tab_result?;
                control_release?;
                return Ok("已切换到下一个标签页。".into());
            }
            if lower.contains("滚动到顶部") || lower.contains("回到顶部") || lower.contains("网页顶部") {
                ensure_browser_foreground()?;
                enigo.key(Key::Home, Direction::Click).map_err(|e| e.to_string())?;
                return Ok("网页已滚动到顶部。".into());
            }
            if lower.contains("滚动到底部") || lower.contains("到页面底部") || lower.contains("网页底部") {
                ensure_browser_foreground()?;
                enigo.key(Key::End, Direction::Click).map_err(|e| e.to_string())?;
                return Ok("网页已滚动到底部。".into());
            }
            if lower.contains("向下滚动") || lower.contains("往下翻") {
                ensure_browser_foreground()?;
                enigo.key(Key::PageDown, Direction::Click).map_err(|e| e.to_string())?;
                return Ok("网页已向下滚动。".into());
            }
            if lower.contains("向上滚动") || lower.contains("往上翻") {
                ensure_browser_foreground()?;
                enigo.key(Key::PageUp, Direction::Click).map_err(|e| e.to_string())?;
                return Ok("网页已向上滚动。".into());
            }
            if lower.contains("返回上一页") || lower.contains("浏览器后退") {
                ensure_browser_foreground()?;
                enigo.key(Key::Alt, Direction::Press).map_err(|e| e.to_string())?;
                enigo.key(Key::LeftArrow, Direction::Click).map_err(|e| e.to_string())?;
                enigo.key(Key::Alt, Direction::Release).map_err(|e| e.to_string())?;
                return Ok("已返回上一页。".into());
            }
            if lower == "刷新" || lower.contains("刷新网页") || lower.contains("刷新页面") {
                ensure_browser_foreground()?;
                enigo.key(Key::F5, Direction::Click).map_err(|e| e.to_string())?;
                return Ok("已刷新网页。".into());
            }

            let query = ["搜索网页", "搜索", "打开网页", "打开网站", "打开网址", "浏览器打开"]
                .iter().find_map(|marker| spoken.find(marker).map(|i| trim_voice_trailing_punctuation(&spoken[i + marker.len()..])))
                .unwrap_or("");
            if query.is_empty() && lower.contains("打开浏览器") {
                open::that_detached("https://www.google.com")
                    .map_err(|e| format!("无法打开默认浏览器：{e}"))?;
                return Ok("已打开默认浏览器。".into());
            }
            if query.is_empty() {
                return Err("可以说：打开 https://example.com，或搜索人工智能新闻。".into());
            }
            let target = if query.starts_with("https://") || query.starts_with("http://") {
                validate_public_web_url(query)?.to_string()
            } else if query.contains('.') && !query.contains(' ') && !query.contains('，') {
                validate_public_web_url(&format!("https://{query}"))?.to_string()
            } else {
                let encoded: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
                format!("https://www.bing.com/search?q={encoded}")
            };
            open::that_detached(&target).map_err(|e| format!("无法打开浏览器：{e}"))?;
            return Ok(if target.contains("bing.com/search") {
                format!("已在浏览器中搜索：{query}")
            } else {
                format!("已打开网页：{target}")
            });
        }

        // WeChat: reuse the current WeChat window when it is already foregrounded.
        // Opening the protocol URL on every command can create/focus a second window
        // and needlessly delay commands that are already inside WeChat.
        let wechat_is_foreground = window_inspection::foreground_process_name()
            .as_deref().is_some_and(is_wechat_process_name);
        // When the user is already inside a WeChat chat, short message commands
        // need not repeat the app name. Route them to WeChat only when it is
        // actually the foreground process; never steal a generic "send" command.
        if lower.contains("微信") || lower.contains("wechat")
            || (wechat_is_foreground && (is_wechat_message_intent(&lower)
                || is_wechat_send_current_draft_command(&lower)
                || is_wechat_read_message_command(&lower)
                || is_wechat_contact_change_prompt(&lower)
                || parse_wechat_contact_switch(spoken).is_some())) {
            let wechat_is_foreground = window_inspection::foreground_process_name()
                .as_deref().is_some_and(is_wechat_process_name);
            if !wechat_is_foreground {
                open::that_detached("weixin://").map_err(|e| format!("无法启动微信：{e}"))?;
                wait_for_foreground_process(
                    &["wechat.exe", "weixin.exe", "wechatappex.exe", "wechatapp.exe"],
                    "微信",
                )?;
                thread::sleep(Duration::from_millis(350));
                ensure_voice_command_not_cancelled(cancel_epoch)?;
            }
            if is_wechat_read_message_command(&lower) {
                let process_id = window_inspection::foreground_process_id()
                    .ok_or_else(|| "无法确认微信活动窗口。".to_string())?;
                if !window_inspection::foreground_process_name().as_deref().is_some_and(is_wechat_process_name) {
                    return Err("微信没有处于前台，未读取聊天消息。".into());
                }
                let visible_text = ui_automation::read_visible_text_for_process(process_id, "微信")?;
                if visible_text.trim().is_empty() {
                    return Ok("当前微信版本没有通过 Windows 辅助功能接口公开聊天消息文字，VoicePilot 暂时无法可靠读取对方回复。消息仍显示在微信窗口中；你可以看屏幕后说“回复：……”继续对话。".into());
                }
                return Ok(format!("微信当前可读取的可见文字：\n{}", visible_text));
            }
            if let Some(query) = parse_wechat_contact_search(spoken).or_else(|| parse_wechat_contact_switch(spoken)) {
                ensure_voice_command_not_cancelled(cancel_epoch)?;
                wait_for_foreground_process(&["wechat.exe", "weixin.exe", "wechatappex.exe", "wechatapp.exe"], "微信")?;
                let process_id = window_inspection::foreground_process_id()
                    .ok_or_else(|| "无法确认微信活动窗口的进程 ID。".to_string())?;
                if !window_inspection::foreground_process_name().as_deref().is_some_and(is_wechat_process_name)
                {
                    return Err("微信没有处于前台，联系人搜索已取消。".into());
                }
                ensure_voice_command_not_cancelled(cancel_epoch)?;
                shortcut(&mut enigo, Key::F)?;
                thread::sleep(Duration::from_millis(300));
                ensure_voice_command_not_cancelled(cancel_epoch)?;
                let initial_focus = wait_for_wechat_search_focus(process_id)?;
                let focus_process = window_inspection::process_name_for_id(initial_focus.process_id);
                if !is_wechat_process_name(&focus_process)
                    || window_inspection::foreground_process_id() != Some(process_id)
                    || !window_inspection::foreground_process_name().as_deref().is_some_and(is_wechat_process_name)
                {
                    return Err(format!(
                        "按下微信搜索快捷键后，当前焦点不属于微信（控件进程：{}）。本次没有输入搜索内容。",
                        focus_process
                    ));
                }
                // The first focused-control read already identifies the active keyboard target.
                // Reuse it instead of making a second COM/UIA focus query that can stall.
                let focus = initial_focus;
                let confirmed_process = window_inspection::process_name_for_id(focus.process_id);
                let qt_search_context = ui_automation::is_wechat_qt_search_context(&focus)
                    && window_inspection::foreground_gui_focus_matches_process(process_id);
                if !is_wechat_process_name(&confirmed_process) || !focus.is_enabled || focus.is_offscreen
                    || !focus.has_keyboard_focus || focus.is_password
                    || !(ui_automation::is_wechat_search_control_summary(&focus) || qt_search_context)
                    || window_inspection::foreground_process_id() != Some(process_id)
                    || !window_inspection::foreground_process_name().as_deref().is_some_and(is_wechat_process_name)
                {
                    return Err(format!(
                        "微信搜索框焦点核验未通过，本次没有输入搜索词。检测结果：控件名称“{}”，类型“{}”，AutomationId“{}”，Class“{}”，进程“{}”，可用={}，屏幕内={}，键盘焦点={}，密码框={}。请检查微信搜索框是否真正获得焦点。",
                        focus.name, focus.control_type, focus.automation_id, focus.class_name,
                        confirmed_process, focus.is_enabled, !focus.is_offscreen,
                        focus.has_keyboard_focus, focus.is_password
                    ));
                }
                if window_inspection::foreground_process_id() != Some(process_id)
                    || !window_inspection::foreground_process_name().as_deref().is_some_and(is_wechat_process_name)
                {
                    return Err("写入搜索词前微信活动窗口发生变化；本次没有输入内容。".into());
                }
                // Prefer real keyboard input over ValuePattern writes. Some WeChat
                // custom controls report a successful UIA value update without
                // dispatching the input events that actually update the search UI.
                // Re-confirm the focused search control immediately before typing.
                let current = if qt_search_context {
                    let current = ui_automation::focused_control_summary()?;
                    if !ui_automation::is_wechat_qt_search_context(&current)
                        || !ui_automation::is_same_control_identity(&current, &focus)
                        || !window_inspection::foreground_gui_focus_matches_process(process_id) {
                        return Err("微信 Qt 搜索上下文在输入前发生变化；本次没有输入搜索词。".into());
                    }
                    current
                } else {
                    ui_automation::verify_wechat_search_control_focus(focus.clone())?
                };
                if current.process_id != focus.process_id
                    || !current.is_enabled || current.is_offscreen || !current.has_keyboard_focus || current.is_password
                    || !(ui_automation::is_wechat_search_control_summary(&current)
                        || (qt_search_context && ui_automation::is_wechat_qt_search_context(&current)))
                    || window_inspection::foreground_process_id() != Some(process_id)
                    || !window_inspection::foreground_process_name().as_deref().is_some_and(is_wechat_process_name)
                {
                    return Err(format!(
                        "微信搜索框在输入前未通过二次焦点核验，没有输入搜索词。当前控件：名称“{}”，类型“{}”，AutomationId“{}”，Class“{}”，进程ID={}，可用={}，屏幕内={}，键盘焦点={}，密码框={}。",
                        current.name, current.control_type, current.automation_id, current.class_name,
                        current.process_id, current.is_enabled, !current.is_offscreen,
                        current.has_keyboard_focus, current.is_password
                    ));
                }
                ensure_voice_command_not_cancelled(cancel_epoch)?;
                if qt_search_context {
                    // UIA exposes only the Qt root in this build. Send UTF-16
                    // keyboard events directly; do not read, overwrite, or clear clipboard.
                    shortcut(&mut enigo, Key::A)?;
                    thread::sleep(Duration::from_millis(100));
                    ensure_voice_command_not_cancelled(cancel_epoch)?;
                    let before_type = ui_automation::focused_control_summary()?;
                    if !ui_automation::is_wechat_qt_search_context(&before_type)
                        || !ui_automation::is_same_control_identity(&before_type, &focus)
                        || window_inspection::foreground_process_id() != Some(process_id)
                        || !window_inspection::foreground_gui_focus_matches_process(process_id) {
                        return Err("微信搜索焦点在输入前发生变化；为避免把搜索词写入聊天消息框，本次操作已取消。".into());
                    }
                    send_unicode_text(query)?;
                    thread::sleep(Duration::from_millis(180));
                    ensure_voice_command_not_cancelled(cancel_epoch)?;
                    if window_inspection::foreground_process_id() != Some(process_id)
                        || !window_inspection::foreground_process_name().as_deref().is_some_and(is_wechat_process_name)
                        || !window_inspection::foreground_gui_focus_matches_process(process_id) {
                        return Err("搜索词已输入，但提交搜索前微信窗口或键盘焦点发生变化；没有发送回车。".into());
                    }
                    enigo.key(Key::Return, Direction::Click)
                        .map_err(|e| format!("搜索词已输入，但提交微信搜索失败：{e}"))?;
                    thread::sleep(Duration::from_millis(180));
                    ensure_voice_command_not_cancelled(cancel_epoch)?;
                    if window_inspection::foreground_process_id() != Some(process_id) {
                        return Err("已提交微信搜索，但提交后活动窗口发生变化；请检查当前窗口。".into());
                    }
                    let completed = complete_wechat_contact_search(process_id, &query)?;
                    return Ok(format!("搜索词已通过 Windows Unicode 键盘事件发送。已向微信发送回车执行搜索。{completed}"));
                }
                shortcut(&mut enigo, Key::A)?;
                // Let the search widget process Select All before injecting Unicode text.
                thread::sleep(Duration::from_millis(80));
                ensure_voice_command_not_cancelled(cancel_epoch)?;
                send_unicode_text(query).map_err(|e| format!("微信搜索框键盘输入失败：{e}"))?;
                // Give WeChat's custom search widget a short moment to process Unicode input
                // before asking UI Automation to read the value back.
                thread::sleep(Duration::from_millis(150));
                ensure_voice_command_not_cancelled(cancel_epoch)?;
                let mut verified = ui_automation::verify_focused_edit_value(focus.clone())?;
                // Retry once for either a readable mismatch or an unavailable readback.
                // Some WeChat builds keep the search edit focused but expose no ValuePattern;
                // Ctrl+A + retype is safe and idempotent when the same field is re-confirmed.
                if verified.as_deref() != Some(query) {
                    let retry_focus = ui_automation::verify_wechat_search_control_focus(focus.clone())?;
                    if !ui_automation::is_same_control_identity(&retry_focus, &focus)
                        || !retry_focus.is_enabled || retry_focus.is_offscreen
                        || !retry_focus.has_keyboard_focus || retry_focus.is_password
                        || !ui_automation::is_wechat_search_control_summary(&retry_focus)
                        || window_inspection::foreground_process_id() != Some(process_id)
                        || !window_inspection::foreground_process_name().as_deref().is_some_and(is_wechat_process_name)
                    {
                        return Err("微信搜索词首次输入未通过核验，且重试前搜索框已失去焦点；请检查当前窗口。".into());
                    }
                    ensure_voice_command_not_cancelled(cancel_epoch)?;
                    shortcut(&mut enigo, Key::A)?;
                    thread::sleep(Duration::from_millis(80));
                    ensure_voice_command_not_cancelled(cancel_epoch)?;
                    send_unicode_text(query).map_err(|e| format!("微信搜索框重试输入失败：{e}"))?;
                    thread::sleep(Duration::from_millis(180));
                    ensure_voice_command_not_cancelled(cancel_epoch)?;
                    verified = ui_automation::verify_focused_edit_value(focus.clone())?;
                }
                let mut fallback_result = None;
                let mut fallback_error = None;
                if verified.as_deref() != Some(query) {
                    match ui_automation::set_wechat_search_value(focus.clone(), query.to_string(), cancel_epoch) {
                        Ok(message) => {
                            fallback_result = Some(message);
                            verified = Some(query.to_string());
                        }
                        Err(error) => fallback_error = Some(error),
                    }
                }
                let write_result = match verified.as_deref() {
                    Some(actual) if actual == query => fallback_result.unwrap_or_else(||
                        "已通过 Windows Unicode 键盘事件输入微信搜索词，并精确读回核验。".to_string()),
                    Some(_) =>
                        return Err("已尝试向微信搜索框输入，但读回内容与搜索词不一致；请检查搜索框，未继续执行。".into()),
                    None => return Err(fallback_error.unwrap_or_else(||
                        "Windows Unicode 键盘输入未能确认，UI Automation 备用写入也不可用；请检查微信搜索框。".into())),
                };
                if window_inspection::foreground_process_id() != Some(process_id)
                    || !window_inspection::foreground_process_name().as_deref().is_some_and(is_wechat_process_name)
                {
                    return Err("搜索词写入后微信活动窗口发生变化；请检查当前窗口，后续操作已停止。".into());
                }
                ensure_voice_command_not_cancelled(cancel_epoch)?;
                enigo.key(Key::Return, Direction::Click)
                    .map_err(|e| format!("搜索词已输入，但提交微信搜索失败：{e}"))?;
                thread::sleep(Duration::from_millis(180));
                ensure_voice_command_not_cancelled(cancel_epoch)?;
                if window_inspection::foreground_process_id() != Some(process_id) {
                    return Err("已提交微信搜索，但提交后活动窗口发生变化；请检查当前窗口。".into());
                }
                let completed = complete_wechat_contact_search(process_id, &query)?;
                return Ok(format!("{write_result} 已发送回车执行微信搜索。{completed}"));
            }
            let recipient = ["给微信", "微信给", "给联系人", "发给"]
                .iter().find_map(|marker| spoken.find(marker).map(|i| {
                    let rest = spoken[i + marker.len()..].trim();
                    rest.split("发消息").next().unwrap_or(rest)
                        .split("发送消息").next().unwrap_or(rest).trim()
                })).unwrap_or("");
            let raw_message = ["发消息", "发送消息", "说", "输入", "回复"]
                .iter().find_map(|marker| spoken.find(marker).map(|i| spoken[i + marker.len()..].trim()))
                .unwrap_or("");
            let (message, send_requested) = split_explicit_send_suffix(raw_message);

            // A named recipient must never be mistaken for the already-open chat.
            // Search and open that contact first; only then use the current-chat composer.
            if recipient.is_empty() {
                if let Some(name) = parse_wechat_named_recipient(spoken) {
                    return Err(format!("这条指令指定了联系人“{name}”。为避免发错人，请先说“微信搜索{name}”，在搜索结果中打开正确聊天，再说“发消息：内容”。"));
                }
            }

            // Current-chat mode: the user has already opened the intended
            // conversation and the caret is in its message composer. Do not
            // press Ctrl+F, re-search a recipient, or attempt app launching.
            if recipient.is_empty() {
                let current_message = parse_wechat_current_chat_message(spoken);
                let send_draft = is_wechat_send_current_draft_command(&lower);
                if current_message.is_some() || send_draft {
                    wait_for_foreground_process(
                        &["wechat.exe", "weixin.exe", "wechatappex.exe", "wechatapp.exe"],
                        "微信",
                    )?;
                    let process_id = window_inspection::foreground_process_id()
                        .ok_or_else(|| "无法确认微信活动窗口的进程 ID。".to_string())?;
                    let ensure_current_chat_focus = || -> Result<(), String> {
                        if window_inspection::foreground_process_id() != Some(process_id)
                            || !window_inspection::foreground_process_name().as_deref().is_some_and(is_wechat_process_name) {
                            return Err("微信活动窗口已变化，未执行消息操作。".into());
                        }
                        let focused = ui_automation::inspect_focused_control()?.focused;
                        let focused_process = window_inspection::process_name_for_id(focused.process_id);
                        let standard_chat_edit = ui_automation::is_wechat_chat_composer_control_summary(&focused)
                            || (is_supported_text_control_type(&focused.control_type)
                                && !ui_automation::is_wechat_search_control_summary(&focused)
                                && window_inspection::foreground_gui_caret_is_in_chat_composer(process_id));
                        // Some Qt WeChat releases expose only the focused top-level
                        // window to UIA. For an explicit "发消息" command, accept that
                        // narrow root identity only when Win32 independently confirms
                        // the keyboard-focus HWND belongs to the same foreground process.
                        let qt_chat_context = ui_automation::is_wechat_qt_root_window(&focused)
                            && window_inspection::foreground_gui_focus_matches_process(process_id)
                            && (window_inspection::foreground_gui_caret_is_in_chat_composer(process_id)
                                || window_inspection::foreground_mouse_cursor_is_in_chat_composer(process_id));
                        if !is_wechat_process_name(&focused_process)
                            || !focused.is_enabled || !focused.has_keyboard_focus
                            || focused.is_password || !(standard_chat_edit || qt_chat_context) {
                            return Err(format!(
                                "当前焦点不是可确认的微信聊天输入位置（控件：{} / {}）。请先点击聊天消息输入框，再重试。",
                                focused.name, focused.control_type
                            ));
                        }
                        Ok(())
                    };
                    ensure_voice_command_not_cancelled(cancel_epoch)?;
                    ensure_current_chat_focus()?;
                    if send_draft {
                        enigo.key(Key::Return, Direction::Click)
                            .map_err(|e| format!("无法发送当前微信草稿：{e}"))?;
                        ensure_current_chat_focus()?;
                        return Ok("已向当前微信聊天输入框发送回车。请确认消息已出现在聊天记录中。".into());
                    }
                    let (message, send_requested) = current_message.unwrap();
                    send_unicode_text(message)
                        .map_err(|e| format!("微信消息输入失败：{e}"))?;
                    ensure_current_chat_focus()?;
                    if send_requested {
                        ensure_voice_command_not_cancelled(cancel_epoch)?;
                        enigo.key(Key::Return, Direction::Click)
                            .map_err(|e| format!("消息已输入，但发送回车失败：{e}"))?;
                        ensure_current_chat_focus()?;
                        return Ok("消息文字已输入，并已向当前微信聊天发送回车。请确认消息出现在聊天记录中。".into());
                    }
                    return Ok("消息已输入到当前微信聊天框，尚未发送。需要发送时请说“发送”。".into());
                }
            }

            if !recipient.is_empty() && !message.is_empty() {
                wait_for_foreground_process(&["wechat.exe", "weixin.exe", "wechatappex.exe", "wechatapp.exe"], "微信")?;
                let wechat_process_id = window_inspection::foreground_process_id()
                    .ok_or_else(|| "无法确认微信活动窗口的进程 ID。".to_string())?;
                let ensure_wechat_foreground = || -> Result<(), String> {
                    let process_name = window_inspection::foreground_process_name();
                    if window_inspection::foreground_process_id() == Some(wechat_process_id)
                        && process_name.as_deref().is_some_and(is_wechat_process_name)
                    {
                        Ok(())
                    } else {
                        Err("微信活动窗口已变化，后续操作已停止，避免把内容输入到其他软件。".into())
                    }
                };
                let ensure_wechat_chat_title = || -> Result<(), String> {
                    ensure_wechat_foreground()?;
                    let title = window_inspection::foreground_window_title().unwrap_or_default();
                    if window_inspection::window_title_identifies_contact(&title, recipient) {
                        Ok(())
                    } else {
                        Err(format!("当前微信窗口标题“{}”无法证明聊天对象是“{}”。为避免发错消息，本次未输入或发送消息。请先手动打开该联系人的聊天窗口后重试。", title, recipient))
                    }
                };
                let ensure_wechat_text_focus = || -> Result<(), String> {
                    ensure_wechat_foreground()?;
                    let context = ui_automation::inspect_focused_control()?;
                    let focused = context.focused;
                    let focused_process = window_inspection::process_name_for_id(focused.process_id);
                    let standard_text_control = is_supported_text_control_type(&focused.control_type);
                    let qt_root_context = ui_automation::is_wechat_qt_root_window(&focused)
                        && window_inspection::foreground_gui_focus_matches_process(wechat_process_id);
                    if !is_wechat_process_name(&focused_process)
                        || !focused.is_enabled || !focused.has_keyboard_focus
                        || focused.is_password || !(standard_text_control || qt_root_context)
                    {
                        return Err(format!(
                            "无法确认微信当前键盘焦点属于可输入文本的位置（控件进程：{focused_process}），后续输入已停止。"
                        ));
                    }
                    Ok(())
                };
                let ensure_wechat_search_focus = || -> Result<(), String> {
                    ensure_wechat_foreground()?;
                    let focused = ui_automation::inspect_focused_control()?.focused;
                    let focused_process = window_inspection::process_name_for_id(focused.process_id);
                    let standard_search = ui_automation::is_wechat_search_control_summary(&focused);
                    let qt_search = ui_automation::is_wechat_qt_root_window(&focused)
                        && window_inspection::foreground_gui_focus_matches_process(wechat_process_id)
                        && window_inspection::foreground_gui_caret_is_in_search_field(wechat_process_id);
                    if !is_wechat_process_name(&focused_process)
                        || !focused.is_enabled || !focused.has_keyboard_focus
                        || focused.is_password || !(standard_search || qt_search) {
                        return Err("无法确认微信搜索输入框已获得焦点；为避免把联系人名称输入到聊天消息中，本次操作已停止。".into());
                    }
                    Ok(())
                };
                let ensure_wechat_chat_composer_focus = || -> Result<(), String> {
                    ensure_wechat_text_focus()?;
                    let focused = ui_automation::inspect_focused_control()?.focused;
                    if ui_automation::is_wechat_qt_root_window(&focused) {
                        if !window_inspection::foreground_gui_caret_is_in_chat_composer(wechat_process_id)
                            && !window_inspection::foreground_mouse_cursor_is_in_chat_composer(wechat_process_id) {
                            return Err("已打开联系人聊天窗口，但无法确认鼠标点击或输入光标位于底部聊天消息框；请点击底部消息输入区域后重试。".into());
                        }
                    } else if !ui_automation::is_wechat_chat_composer_control_summary(&focused)
                        && !window_inspection::foreground_gui_caret_is_in_chat_composer(wechat_process_id) {
                        return Err("当前焦点无法确认是微信聊天消息输入框；本次没有输入消息。请点击底部消息输入框后重试。".into());
                    }
                    Ok(())
                };
                ensure_voice_command_not_cancelled(cancel_epoch)?;
                ensure_wechat_foreground()?;
                shortcut(&mut enigo, Key::F)?;
                ensure_wechat_foreground()?;
                thread::sleep(Duration::from_millis(300));
                ensure_voice_command_not_cancelled(cancel_epoch)?;
                ensure_voice_command_not_cancelled(cancel_epoch)?;
                ensure_wechat_search_focus()?;
                send_unicode_text(recipient).map_err(|e| format!("无法输入微信联系人：{e}"))?;
                ensure_wechat_search_focus()?;
                enigo.key(Key::Return, Direction::Click).map_err(|e| e.to_string())?;
                ensure_wechat_foreground()?;
                thread::sleep(Duration::from_millis(900));
                ensure_voice_command_not_cancelled(cancel_epoch)?;
                ensure_wechat_text_focus()?;
                ensure_wechat_chat_title()?;
                if send_requested {
                    ensure_wechat_chat_title()?;
                    let process_id = window_inspection::foreground_process_id()
                        .ok_or_else(|| "无法确认微信当前活动窗口，因此没有发送消息。".to_string())?;
                    let matches = ui_automation::find_named_controls(process_id, recipient.to_string())?;
                    let exact_matches = matches.iter()
                        .filter(|control| control.name.trim().eq_ignore_ascii_case(recipient))
                        .count();
                    if exact_matches != 1 {
                        return Err(format!("无法在微信当前窗口中唯一确认联系人“{recipient}”（找到 {exact_matches} 个精确匹配项），因此没有发送消息。"));
                    }
                }
                ensure_wechat_chat_composer_focus()?;
                send_unicode_text(message).map_err(|e| format!("无法输入微信消息：{e}"))?;
                ensure_wechat_chat_composer_focus()?;
                if send_requested {
                    let process_id = window_inspection::foreground_process_id()
                        .ok_or_else(|| "消息已输入，但无法确认微信仍处于前台，因此没有点击发送。".to_string())?;
                    ensure_wechat_foreground()?;
                    return ui_automation::click_named_control(process_id, "发送".into(), "button".into())
                        .map(|_| "已向微信中唯一匹配的“发送”按钮发出调用。UI Automation 无法通用验证对方是否收到消息。".to_string())
                        .map_err(|error| format!("消息已输入到“{recipient}”聊天框，但发送按钮调用失败：{error}"));
                }
                return Ok(format!("已为“{recipient}”填写微信消息草稿。需要发送时，请明确说“然后发送”。"));
            }
            if is_wechat_contact_change_prompt(&lower) {
                return Ok("可以换联系人。请说“微信搜索联系人姓名”或“切换到联系人姓名”，再在搜索结果中打开正确的聊天窗口。".into());
            }
            if is_wechat_followup_prompt(&lower) {
                return Ok("请先确认已打开正确联系人的聊天窗口，并让光标停在底部消息输入框，然后说“回复：你要发送的内容”；说“回复：内容，然后发送”可直接发送。".into());
            }
            return Ok("微信已在前台。你可以说“微信搜索联系人姓名”查找联系人；点击正确搜索结果进入聊天后，说“发消息：内容”或“回复：内容”。".into());
        }

        // Excel: launch workbook app and fill the active row with spoken values.
        if lower.contains("excel") || lower.contains("表格") || lower.contains("工作簿") || lower.contains("记录数据") {
            if let Some(next_sheet) = excel_sheet_navigation_direction(spoken) {
                let excel_process_id = window_inspection::foreground_process_id()
                    .filter(|_| window_inspection::foreground_process_name().as_deref().is_some_and(is_excel_process_name))
                    .ok_or_else(|| "请先把 Excel 窗口切换到前台，再说切换工作表；本次没有向其他软件发送按键。".to_string())?;
                enigo.key(Key::Control, Direction::Press).map_err(|e| e.to_string())?;
                let page_key = if next_sheet { Key::PageDown } else { Key::PageUp };
                let page_result = enigo.key(page_key, Direction::Click).map_err(|e| e.to_string());
                let release_result = enigo.key(Key::Control, Direction::Release).map_err(|e| e.to_string());
                page_result?;
                release_result?;
                if window_inspection::foreground_process_id() != Some(excel_process_id)
                    || !window_inspection::foreground_process_name().as_deref().is_some_and(is_excel_process_name)
                {
                    return Err("切换按键已发出，但 Excel 活动窗口发生变化；请检查当前工作表。".into());
                }
                return Ok(if next_sheet { "已切换到 Excel 下一个工作表。" } else { "已切换到 Excel 上一个工作表。" }.into());
            }
            let excel_is_foreground = window_inspection::foreground_process_name()
                .as_deref().is_some_and(is_excel_process_name);
            if !excel_is_foreground {
                open::that_detached("ms-excel:").map_err(|e| format!("无法启动 Excel：{e}"))?;
                wait_for_foreground_process(&["excel.exe"], "Excel")?;
                thread::sleep(Duration::from_millis(350));
            }
            let data = ["记录数据", "记录", "录入", "填写", "输入", "excel"]
                .iter().filter_map(|marker| spoken.find(marker).map(|i| &spoken[i + marker.len()..]))
                .map(str::trim).find(|value| !value.is_empty()).unwrap_or("");
            if data.is_empty() {
                return Ok("已启动 Excel。请说“Excel记录 日期，项目，数量，备注”，我会从当前选中单元格开始填写。".into());
            }
            // Keep empty fields so later values never shift into the wrong columns.
            // An empty field advances with Tab but is never typed into the existing cell.
            let values = parse_excel_row_values(data)?;
            if !is_excel_process_name(&window_inspection::foreground_process_name().unwrap_or_default()) {
                return Err("Excel 没有处于前台，数据录入已取消。".into());
            }
            let excel_process_id = window_inspection::foreground_process_id()
                .ok_or_else(|| "无法确认 Excel 活动窗口的进程 ID。".to_string())?;
            for (index, value) in values.iter().enumerate() {
                ensure_voice_command_not_cancelled(cancel_epoch)?;
                if window_inspection::foreground_process_id() != Some(excel_process_id)
                    || !window_inspection::foreground_process_name().as_deref().is_some_and(is_excel_process_name)
                {
                    return Err(format!("填写第 {} 个单元格前，Excel 活动窗口已变化；后续输入已停止。", index + 1));
                }
                // Excel needs only the current keyboard-focus summary here.
                // Avoid enumerating the full visible control tree for every cell.
                let cell = ui_automation::focused_control_summary()?;
                if cell.process_id != excel_process_id || !cell.is_enabled
                    || !cell.has_keyboard_focus || cell.is_offscreen
                    || !is_supported_excel_cell_focus(&cell.control_type, &cell.name)
                {
                    return Err(format!(
                        "第 {} 个值尚未输入：VoicePilot 无法确认 Excel 当前焦点是工作表单元格（当前控件：{} / {}）。请先在工作表中选中目标单元格，再重试。",
                        index + 1,
                        if cell.name.is_empty() { "未命名控件" } else { &cell.name },
                        if cell.control_type.is_empty() { "未知类型" } else { &cell.control_type }
                    ));
                }
                if !value.is_empty() {
                    ensure_voice_command_not_cancelled(cancel_epoch)?;
                    enigo.text(value).map_err(|e| format!("Excel 单元格输入失败：{e}"))?;
                    if window_inspection::foreground_process_id() != Some(excel_process_id)
                        || !window_inspection::foreground_process_name().as_deref().is_some_and(is_excel_process_name)
                    {
                        return Err(format!("第 {} 个单元格输入过程中活动窗口发生变化；后续输入已停止。", index + 1));
                    }
                    ui_automation::verify_focused_excel_cell_value(excel_process_id, value.clone())
                        .map_err(|error| format!("第 {} 个单元格的文字已发送，但未能完成准确读回核验：{} 后续输入已停止。", index + 1, error))?;
                }
                if index + 1 < values.len() {
                    ensure_voice_command_not_cancelled(cancel_epoch)?;
                    enigo.key(Key::Tab, Direction::Click).map_err(|e| e.to_string())?;
                    if window_inspection::foreground_process_id() != Some(excel_process_id)
                        || !window_inspection::foreground_process_name().as_deref().is_some_and(is_excel_process_name)
                    {
                        return Err(format!("第 {} 个单元格输入后活动窗口发生变化；后续输入已停止。", index + 1));
                    }
                }
            }
            let blank_count = values.iter().filter(|value| value.is_empty()).count();
            return Ok(format!("已处理 Excel 当前行 {} 个字段，其中 {} 个非空单元格已逐格读回核验，{} 个空字段已跳过并保留列位置。请检查结果后保存；VoicePilot 不会覆盖或删除工作簿。", values.len(), values.len() - blank_count, blank_count));
        }

        // Generic text entry is allowed only into a verified, focused, non-password text control.
        if lower.starts_with("输入") || lower.starts_with("键入") || lower.starts_with("填写") || lower.starts_with("打字") {
            let text = ["输入", "键入", "填写", "打字"]
                .iter()
                .find_map(|marker| spoken.strip_prefix(marker).map(str::trim))
                .unwrap_or("")
                .trim_start_matches(|c| c == '：' || c == ':' || c == '，' || c == ',')
                .trim();
            if text.is_empty() {
                return Err("请说出要输入的具体文字。".into());
            }
            // Text entry needs only the current keyboard-focus owner. Avoid the
            // full visible-control tree scan here: rich chat composers (including
            // WeChat) can expose large/custom trees and stall otherwise simple dictation.
            let focused = ui_automation::focused_control_summary()?;
            let is_text_control = is_supported_text_control_type(&focused.control_type);
            if !focused.is_enabled || !focused.has_keyboard_focus || focused.is_password
                || !is_text_control || focused.process_id == 0
                || window_inspection::foreground_process_id() != Some(focused.process_id)
            {
                return Err("我没有确认到当前活动应用中一个已获得焦点的普通文本输入框。为避免把文字输入到错误位置，本次没有输入。请先点选目标输入框，再说“输入……” 。".into());
            }
            ensure_voice_command_not_cancelled(cancel_epoch)?;
            enigo.text(text).map_err(|e| format!("文字输入失败：{e}"))?;
            ensure_voice_command_not_cancelled(cancel_epoch)?;
            let after = ui_automation::focused_control_summary()?;
            if after.process_id != focused.process_id || !after.is_enabled
                || !after.has_keyboard_focus || after.is_password
                || !is_supported_text_control_type(&after.control_type)
                || window_inspection::foreground_process_id() != Some(focused.process_id)
            {
                return Err("文字已发送到输入框，但输入后无法确认原输入框仍处于焦点；请检查是否完整输入，未继续执行后续操作。".into());
            }
            return Ok(format!("已向当前输入框输入 {} 个字符，并确认焦点仍在原应用。尚未提交表单或发送内容。", text.chars().count()));
        }

        // Small compatibility fallback from the previous preview.
        let app = if lower.contains("记事本") || lower.contains("notepad") {
            Some(("notepad.exe", "记事本"))
        } else if lower.contains("计算器") || lower.contains("calculator") {
            Some(("calc.exe", "计算器"))
        } else if lower.contains("画图") || lower.contains("paint") {
            Some(("mspaint.exe", "画图"))
        } else if lower.contains("文件资源管理器") || lower.contains("资源管理器") || lower.contains("explorer") {
            Some(("explorer.exe", "文件资源管理器"))
        } else if lower.contains("word") || lower.contains("文字处理") || lower.contains("打开文档软件") {
            Some(("WINWORD.EXE", "Word"))
        } else if lower.contains("powerpoint") || lower.contains("幻灯片") {
            Some(("POWERPNT.EXE", "PowerPoint"))
        } else if lower.contains("outlook") || lower.contains("邮件客户端") {
            Some(("OUTLOOK.EXE", "Outlook"))
        } else if lower.contains("任务管理器") {
            Some(("taskmgr.exe", "任务管理器"))
        } else if lower.contains("chrome") || lower.contains("谷歌浏览器") {
            Some(("chrome.exe", "Chrome"))
        } else if lower.contains("edge") || lower.contains("微软浏览器") {
            Some(("msedge.exe", "Edge"))
        } else { None }.ok_or_else(|| "暂不支持打开这个应用。你可以说：打开记事本、计算器、画图、文件资源管理器、Chrome、Edge、Word、Excel 或 PowerPoint。".to_string())?;
        std::process::Command::new(app.0).spawn().map_err(|e| format!("无法打开{}：{e}", app.1))?;
        let text = ["并输入", "然后输入", "输入"].iter()
            .find_map(|marker| spoken.find(marker).map(|i| spoken[i + marker.len()..].trim()))
            .unwrap_or("");
        if !text.is_empty() && app.0 == "notepad.exe" {
            thread::sleep(Duration::from_millis(800));
            wait_for_foreground_process(&["notepad.exe"], "记事本")?;
            enigo.text(text).map_err(|e| format!("无法输入文本：{e}"))?;
        }
        Ok(format!("已打开{}。", app.1))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = lower;
        Err("桌面语音控制目前仅支持 Windows 版本。".into())
    }
}

/// Opens a user-supplied public website in the default browser.
/// This is the only external desktop action enabled in the MVP.
fn validate_public_web_url(input: &str) -> Result<Url, String> {
    let input = input.trim();
    if input.is_empty() || input.len() > 2048 {
        return Err("Enter a website address up to 2048 characters.".into());
    }
    let parsed = Url::parse(input)
        .map_err(|_| "Enter a complete website address beginning with https:// or http://.".to_string())?;
    if parsed.scheme() != "https" && parsed.scheme() != "http" {
        return Err("For safety, VoicePilot can only open HTTP or HTTPS websites.".into());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("Website addresses containing embedded usernames or passwords are blocked.".into());
    }
    let host = parsed.host_str()
        .ok_or_else(|| "The website address must include a public hostname.".to_string())?
        .to_ascii_lowercase();
    if host == "localhost" || host.ends_with(".localhost")
        || host.ends_with(".local") || host.ends_with(".internal")
    {
        return Err("Local network and device addresses are blocked in this release.".into());
    }
    // Url::host_str() keeps brackets around IPv6 literals, so remove them before parsing.
    let ip_host = host.strip_prefix('[').and_then(|value| value.strip_suffix(']')).unwrap_or(&host);
    if let Ok(ip) = ip_host.parse::<IpAddr>() {
        let is_non_public = match ip {
            IpAddr::V4(ip) => ip.is_private() || ip.is_loopback() || ip.is_link_local()
                || ip.is_unspecified() || ip.is_multicast(),
            IpAddr::V6(ip) => ip.is_loopback() || ip.is_unspecified() || ip.is_unique_local()
                || ip.is_unicast_link_local() || ip.is_multicast(),
        };
        if is_non_public {
            return Err("Private or local IP addresses are blocked.".into());
        }
    }
    Ok(parsed)
}

#[tauri::command]
fn inspect_open_windows() -> Vec<window_inspection::WindowSummary> {
    window_inspection::list_visible_windows()
}

#[tauri::command]
fn open_website(url: String, user_confirmed: bool) -> Result<String, String> {
    if !user_confirmed {
        return Err("Opening a website requires explicit user confirmation.".into());
    }
    let safe_url = validate_public_web_url(&url)?;
    let host = safe_url.host_str().unwrap_or("website").to_string();
    open::that_detached(safe_url.as_str())
        .map_err(|_| "Windows could not open the website in the default browser.".to_string())?;
    Ok(format!("Opened {host} in your default browser."))
}

#[tauri::command]
async fn get_ollama_status() -> OllamaStatus {
    local_ai::OllamaProvider::new().status().await
}

fn build_ollama_status(installed_models: Vec<String>) -> OllamaStatus {
    let text_model_installed = installed_models.iter().any(|name| name == "qwen2.5:3b");
    let vision_model_installed = installed_models.iter().any(|name| name == "qwen2.5vl:3b");
    let message = if text_model_installed && vision_model_installed {
        "Ollama is ready. Both recommended local models are installed.".into()
    } else if text_model_installed || vision_model_installed {
        "Ollama is running. One or more recommended models still need to be installed.".into()
    } else {
        "Ollama is running, but the recommended VoicePilot models are not installed yet.".into()
    };
    OllamaStatus { available: true, text_model_installed, vision_model_installed, installed_models, message }
}

#[tauri::command]
fn get_local_runtime_manifest() -> local_runtime::RuntimeManifest {
    local_runtime::recommended_manifest()
}


#[tauri::command]
fn get_local_ai_install_status(app: AppHandle) -> Result<local_runtime::InstallStatus, String> {
    let root = app.path().app_data_dir()
        .map_err(|e| format!("Cannot resolve app data directory: {e}"))?
        .join("ai-runtime");
    Ok(local_runtime::install_status(&root))
}

#[tauri::command]
async fn install_local_ai_assets(app: AppHandle) -> Result<local_runtime::InstallStatus, String> {
    let root = app.path().app_data_dir()
        .map_err(|e| format!("Cannot resolve app data directory: {e}"))?
        .join("ai-runtime");
    tauri::async_runtime::spawn_blocking(move || local_runtime::install_assets(&root))
        .await
        .map_err(|e| format!("Local AI installer task failed: {e}"))?
}

#[tauri::command]
async fn get_local_ai_server_status() -> bool {
    local_runtime::server_running()
}

#[tauri::command]
async fn start_local_ai_server(app: AppHandle) -> Result<bool, String> {
    let root = app.path().app_data_dir()
        .map_err(|e| format!("Cannot resolve app data directory: {e}"))?
        .join("ai-runtime");
    tauri::async_runtime::spawn_blocking(move || local_runtime::start_server(&root))
        .await
        .map_err(|e| format!("Local AI startup task failed: {e}"))?
}

#[tauri::command]
async fn stop_local_ai_server() -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(local_runtime::stop_server)
        .await
        .map_err(|e| format!("Local AI shutdown task failed: {e}"))?
}

fn contains_unsupported_workflow_app(transcript: &str) -> bool {
    let normalized = transcript.to_lowercase();
    ["word", "文字处理", "记事本", "notepad", "powerpoint", "幻灯片", "outlook", "邮件客户端"]
        .iter().any(|term| normalized.contains(term))
}

fn contains_multiple_app_groups(transcript: &str) -> bool {
    let app_groups = [
        ["浏览器", "网页", "网站", "browser", "webpage", "website", "chrome", "谷歌浏览器", "edge", "微软浏览器"].as_slice(),
        ["微信", "wechat"].as_slice(),
        ["excel", "表格", "工作簿"].as_slice(),
        ["word", "文字处理"].as_slice(),
        ["记事本", "notepad"].as_slice(),
        ["powerpoint", "幻灯片"].as_slice(),
        ["outlook", "邮件客户端"].as_slice(),
    ];
    // Message bodies are user-authored content, not app-routing instructions.
    // Do not classify a WeChat message that merely mentions "browser", "Excel",
    // etc. as a cross-app workflow.
    let message_markers = ["发送消息", "发一条消息", "发消息", "回复", "回消息", "继续对话"];
    let command_end = message_markers.iter()
        .filter_map(|marker| transcript.find(marker).map(|index| index + marker.len()))
        .min()
        .unwrap_or(transcript.len());
    let command_context = &transcript[..command_end];
    let normalized = command_context.to_lowercase();
    let mentions_multiple_apps =
        app_groups.iter().filter(|group| group.iter().any(|term| normalized.contains(term))).count() > 1;
    // Treat common transfer verbs as cross-app sequencing too. Users often
    // omit an explicit "然后" when dictating a hand-off such as "把结果发给微信"
    // or "把金额记到 Excel". Keep this gate conservative: multiple app groups
    // must still be named before any transfer marker can block execution.
    let describes_sequential_work =
        [
            "然后", "接着", "随后", "依次", "再把", "再到", "复制到",
            "粘贴到", "填入", "录入到", "写入到", "写到", "记到",
            "导入到", "导出到", "发送到", "发给", "转到", "切换到",
            "and then", "send to", "copy to", "paste into", "write to",
        ]
            .iter().any(|marker| normalized.contains(marker))
        || normalized.contains(" to ")
        || (normalized.contains("first") && normalized.contains("then"));
    mentions_multiple_apps && describes_sequential_work
}


fn workflow_window_for(app: &workflow::WorkflowApp) -> Result<window_inspection::WindowSummary, String> {
    let matches: Vec<_> = window_inspection::list_visible_windows().into_iter().filter(|w| {
        let p = w.process_name.to_ascii_lowercase();
        match app {
            workflow::WorkflowApp::Browser => is_supported_browser_process(&p),
            workflow::WorkflowApp::Wechat => matches!(p.as_str(), "wechat.exe" | "weixin.exe" | "wechatappex.exe" | "wechatapp.exe"),
            workflow::WorkflowApp::Excel => p == "excel.exe",
        }
    }).collect();
    if let Some(foreground) = matches.iter().find(|window| window.is_foreground) {
        return Ok((*foreground).clone());
    }
    match matches.len() {
        0 => Err(format!("没有找到已打开的{}窗口。请先打开该软件，再重新说出完整任务。", app.label())),
        1 => Ok(matches[0].clone()),
        _ => Err(format!("检测到多个{}窗口且无法确认唯一目标。请先切换到要操作的那个窗口，再重试。", app.label())),
    }
}

async fn execute_cross_app_workflow(task: String) -> Result<agent_executor::AgentExecutionResult, String> {
    // Sensitive-action authorization must always be checked against the user's
    // original utterance, never against an LLM-rewritten phase description.
    let original_user_task = task.clone();
    let plan = local_ai::LlamaCppProvider::new().generate_workflow_plan(task, &AGENT_CANCEL_REQUESTED).await?;
    let mut outcomes = Vec::new();
    let mut completed_phases = 0usize;
    let mut previous_phase_visible_controls = String::new();
    for (index, phase) in plan.phases.iter().enumerate() {
        if AGENT_CANCEL_REQUESTED.load(Ordering::SeqCst) {
            return Err(format!("任务已停止；已完成 {} 个阶段、{} 个动作。", completed_phases, outcomes.len()));
        }
        let selected = match workflow_window_for(&phase.app) {
            Ok(window) => window,
            Err(error) if error.starts_with("没有找到已打开的") => {
                let launch_result = match &phase.app {
                    workflow::WorkflowApp::Browser => open::that_detached("https://www.google.com"),
                    workflow::WorkflowApp::Wechat => open::that_detached("weixin://"),
                    workflow::WorkflowApp::Excel => open::that_detached("ms-excel:"),
                };
                launch_result.map_err(|e| format!("无法启动{}：{}；{}", phase.app.label(), e, error))?;
                let mut found = None;
                for _ in 0..24 {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    match workflow_window_for(&phase.app) {
                        Ok(window) => { found = Some(window); break; }
                        Err(next_error) if next_error.starts_with("检测到多个") => return Err(next_error),
                        Err(_) => {}
                    }
                }
                found.ok_or_else(|| format!("已请求启动{}，但等待 6 秒后仍未检测到可用窗口。", phase.app.label()))?
            }
            Err(error) => return Err(format!("第 {} 阶段（{}）未执行：{} 已完成 {} 个阶段、{} 个动作。", index + 1, phase.app.label(), error, completed_phases, outcomes.len())),
        };
        window_inspection::manage_window("activate", Some(&selected.title))
            .map_err(|e| format!("无法切换到{}：{} 已完成 {} 个阶段。", phase.app.label(), e, completed_phases))?;
        let foreground = window_inspection::foreground_window().ok_or_else(|| "切换应用后无法确认活动窗口。".to_string())?;
        if foreground.process_id != selected.process_id || !foreground.process_name.eq_ignore_ascii_case(&selected.process_name) {
            return Err(format!("切换到{}后活动窗口身份不匹配；后续操作已停止。", phase.app.label()));
        }
        let context = tauri::async_runtime::spawn_blocking(ui_automation::inspect_focused_control).await
            .map_err(|e| format!("读取{}界面失败：{e}", phase.app.label()))??;
        if context.focused.process_id != foreground.process_id || window_inspection::foreground_process_id() != Some(foreground.process_id) {
            return Err(format!("读取{}界面期间活动窗口发生变化；后续操作已停止。", phase.app.label()));
        }
        let context_json = serde_json::to_string(&serde_json::json!({
            "foregroundProcessId": foreground.process_id,
            "foregroundProcessName": foreground.process_name.to_ascii_lowercase(),
            "focused": context.focused,
            "visibleControls": context.visible_controls,
            "previousPhaseVisibleControls": previous_phase_visible_controls
        })).map_err(|_| "无法整理桌面观察信息。".to_string())?;
        let phase_plan = local_ai::LlamaCppProvider::new()
            .generate_action_plan(phase.task.clone(), context_json, &AGENT_CANCEL_REQUESTED).await
            .map_err(|e| format!("第 {} 阶段（{}）规划失败：{} 已完成 {} 个阶段、{} 个动作。", index + 1, phase.app.label(), e, completed_phases, outcomes.len()))?;
        if phase_plan.target_process != foreground.process_name.to_ascii_lowercase()
            || !window_inspection::foreground_window().is_some_and(|w| w.process_id == foreground.process_id && w.process_name.eq_ignore_ascii_case(&foreground.process_name)) {
            return Err(format!("第 {} 阶段执行前目标窗口发生变化；后续操作已停止。", index + 1));
        }
        let user_authorization_task = original_user_task.clone();
        let result = tauri::async_runtime::spawn_blocking(move || agent_executor::execute_plan(
            phase_plan, user_authorization_task, foreground.process_id, foreground.process_name, &AGENT_CANCEL_REQUESTED
        )).await.map_err(|e| format!("第 {} 阶段执行线程失败：{e}", index + 1))?;
        match result {
            Ok(r) => {
                outcomes.extend(r.outcomes);
                completed_phases += 1;
                // Capture the post-action visible accessibility names so the next app phase
                // can use information exposed by the previous screen (for example, a search result).
                let after = tauri::async_runtime::spawn_blocking(ui_automation::inspect_focused_control)
                    .await
                    .map_err(|e| format!("读取第 {} 阶段完成后的界面失败：{e}", index + 1))??;
                if after.focused.process_id == selected.process_id {
                    let visible_page_text = if matches!(&phase.app, workflow::WorkflowApp::Browser) {
                        ui_automation::read_visible_text(selected.process_id).unwrap_or_default()
                    } else {
                        String::new()
                    };
                    previous_phase_visible_controls = serde_json::to_string(&serde_json::json!({
                        "controls": after.visible_controls,
                        "visiblePageText": visible_page_text
                    })).unwrap_or_default();
                } else {
                    return Err(format!("第 {} 阶段完成后活动窗口发生变化，未向后续软件传递未经确认的界面信息。", index + 1));
                }
            }
            Err(e) => return Err(format!("第 {} 阶段（{}）中止：{} 已完成 {} 个阶段、{} 个动作；后续阶段未执行。", index + 1, phase.app.label(), e, completed_phases, outcomes.len())),
        }
    }
    let completed_actions = outcomes.len();
    let unverified = outcomes.iter().filter(|o| !o.verified).count();
    Ok(agent_executor::AgentExecutionResult {
        summary: plan.summary, completed_actions, outcomes,
        message: if unverified == 0 { format!("跨软件任务已完成：{} 个阶段、{} 个动作均已验证。", completed_phases, completed_actions) }
            else { format!("跨软件任务已完成 {} 个阶段、{} 个动作；其中 {} 个动作无法验证应用内最终结果。", completed_phases, completed_actions, unverified) }
    })
}

#[tauri::command]
async fn execute_agent_task(app: AppHandle, task: String) -> Result<agent_executor::AgentExecutionResult, String> {
    let task = task.trim().to_string();
    if task.is_empty() || task.chars().count() > 2000 {
        return Err("请说出 1 到 2000 个字符的具体任务。".into());
    }
    {
        let _control = AGENT_TASK_CONTROL.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if AGENT_TASK_RUNNING.load(Ordering::SeqCst) {
            return Err("当前已有一个桌面任务正在执行。".to_string());
        }
        AGENT_CANCEL_REQUESTED.store(false, Ordering::SeqCst);
        AGENT_TASK_RUNNING.store(true, Ordering::SeqCst);
    }
    let _guard = AgentTaskGuard;

    let root = app.path().app_data_dir()
        .map_err(|e| format!("Cannot resolve app data directory: {e}"))?
        .join("ai-runtime");
    tauri::async_runtime::spawn_blocking(move || local_runtime::start_server(&root))
        .await
        .map_err(|e| format!("Local AI startup task failed: {e}"))??;
    if AGENT_CANCEL_REQUESTED.load(Ordering::SeqCst) {
        return Err("任务已停止；不会继续读取桌面或生成操作计划。".into());
    }
    if contains_multiple_app_groups(&task) {
        if contains_unsupported_workflow_app(&task) {
            return Err("目前跨软件连续执行只支持浏览器、微信和 Excel；检测到其他软件，本次任务未执行。".into());
        }
        return execute_cross_app_workflow(task).await;
    }

    let foreground = window_inspection::foreground_window()
        .ok_or_else(|| "无法确认当前活动窗口。请先切换到要操作的软件，再说出任务。".to_string())?;
    let target_process_id = foreground.process_id;
    let target_process_name = foreground.process_name.to_ascii_lowercase();

    let context = tauri::async_runtime::spawn_blocking(ui_automation::inspect_focused_control)
        .await
        .map_err(|e| format!("Desktop observation task failed: {e}"))??;
    if AGENT_CANCEL_REQUESTED.load(Ordering::SeqCst) {
        return Err("任务已停止；不会生成或执行操作计划。".into());
    }
    if context.focused.process_id != target_process_id {
        return Err("活动窗口在读取界面信息时发生变化，本次任务没有执行。".into());
    }
    let context_json = serde_json::to_string(&serde_json::json!({
        "foregroundProcessId": target_process_id,
        "foregroundProcessName": target_process_name,
        "focused": context.focused,
        "visibleControls": context.visible_controls
    })).map_err(|_| "无法整理当前桌面观察信息。".to_string())?;

    let user_task = task.clone();
    let plan = local_ai::LlamaCppProvider::new()
        .generate_action_plan(task, context_json, &AGENT_CANCEL_REQUESTED)
        .await?;
    if AGENT_CANCEL_REQUESTED.load(Ordering::SeqCst) {
        return Err("任务已停止；操作计划不会执行。".into());
    }
    if plan.target_process != target_process_name.to_ascii_lowercase() {
        return Err("本地模型返回的目标应用与当前活动应用不一致，已拒绝执行。".into());
    }
    let foreground_after_planning = window_inspection::foreground_window();
    if !foreground_after_planning.as_ref().map(|window| {
        window.process_id == target_process_id
            && window.process_name.eq_ignore_ascii_case(&target_process_name)
    }).unwrap_or(false) {
        return Err("生成任务计划期间活动窗口发生变化，已拒绝执行。".into());
    }

    tauri::async_runtime::spawn_blocking(move || {
        agent_executor::execute_plan(
            plan,
            user_task,
            target_process_id,
            target_process_name,
            &AGENT_CANCEL_REQUESTED,
        )
    })
    .await
    .map_err(|e| format!("Desktop agent worker failed: {e}"))?
}

#[tauri::command]
fn cancel_voice_command() -> bool {
    VOICE_COMMAND_CANCEL_EPOCH.fetch_add(1, Ordering::SeqCst);
    true
}

#[tauri::command]
fn cancel_agent_task() -> bool {
    let _control = AGENT_TASK_CONTROL.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let running = AGENT_TASK_RUNNING.load(Ordering::SeqCst);
    if running {
        AGENT_CANCEL_REQUESTED.store(true, Ordering::SeqCst);
    }
    running
}

#[tauri::command]
async fn plan_task(app: AppHandle, task: String, _model: Option<String>) -> Result<TaskPlan, String> {
    let root = app.path().app_data_dir()
        .map_err(|e| format!("Cannot resolve app data directory: {e}"))?
        .join("ai-runtime");
    tauri::async_runtime::spawn_blocking(move || local_runtime::start_server(&root))
        .await
        .map_err(|e| format!("Local AI startup task failed: {e}"))??;
    let desktop_context = tauri::async_runtime::spawn_blocking(ui_automation::inspect_focused_control)
        .await
        .ok()
        .and_then(|result| result.ok());
    let context_json = desktop_context
        .and_then(|context| serde_json::to_string(&context).ok());
    local_ai::LlamaCppProvider::new().generate_plan(task, context_json).await
}

/// Sends a user-selected image only to the local Ollama vision endpoint.
#[tauri::command]
async fn analyze_image(image_base64: String, mime_type: String, prompt: Option<String>, model: Option<String>) -> Result<String, String> {
    local_ai::OllamaProvider::new().analyze_image(image_base64, mime_type, prompt, model).await
}

#[tauri::command]
fn validate_speech_audio(audio_base64: String) -> Result<speech_recognition::SpeechAudioInfo, String> {
    speech_recognition::validate_base64_wav(&audio_base64)
}

#[tauri::command]
fn save_task(app: AppHandle, task: String) -> Result<TaskEntry, String> {
    let task = task.trim();
    if task.is_empty() || task.chars().count() > 4000 {
        return Err("Task must contain 1–4000 characters.".into());
    }
    let created_at = SystemTime::now().duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?.as_millis() as i64;
    let entry = TaskEntry {
        id: Uuid::new_v4().to_string(),
        task: task.to_string(),
        created_at,
        status: "saved-local".into(),
    };
    let conn = open_database(&app)?;
    conn.execute(
        "INSERT INTO tasks (id, task, created_at, status) VALUES (?1, ?2, ?3, ?4)",
        params![entry.id, entry.task, entry.created_at, entry.status],
    ).map_err(|e| format!("Cannot save task: {e}"))?;
    conn.execute(
        "DELETE FROM tasks WHERE id NOT IN (SELECT id FROM tasks ORDER BY created_at DESC LIMIT 100)",
        [],
    ).map_err(|e| format!("Cannot enforce task history limit: {e}"))?;
    Ok(entry)
}

#[tauri::command]
fn list_tasks(app: AppHandle) -> Result<Vec<TaskEntry>, String> {
    let conn = open_database(&app)?;
    let mut stmt = conn.prepare(
        "SELECT id, task, created_at, status FROM tasks ORDER BY created_at DESC LIMIT 100"
    ).map_err(|e| format!("Cannot query task history: {e}"))?;
    let rows = stmt.query_map([], |row| Ok(TaskEntry {
        id: row.get(0)?,
        task: row.get(1)?,
        created_at: row.get(2)?,
        status: row.get(3)?,
    })).map_err(|e| format!("Cannot read task history: {e}"))?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| format!("Cannot decode task history: {e}"))
}

#[tauri::command]
fn clear_tasks(app: AppHandle) -> Result<(), String> {
    let conn = open_database(&app)?;
    conn.execute("DELETE FROM tasks", []).map_err(|e| format!("Cannot clear task history: {e}"))?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_runtime_status,
            inspect_open_windows,
            open_website,
            execute_voice_command,
            cancel_voice_command,
            get_ollama_status,
            get_local_runtime_manifest,
            get_local_ai_install_status,
            install_local_ai_assets,
            get_local_ai_server_status,
            start_local_ai_server,
            stop_local_ai_server,
            evaluate_action_proposal,
            plan_task,
            execute_agent_task,
            cancel_agent_task,
            analyze_image,
            save_task,
            list_tasks,
            clear_tasks,
            validate_speech_audio,
            has_tencent_asr_credentials,
            save_tencent_asr_credentials,
            recognize_speech_wav
        ])
        .build(tauri::generate_context!())
        .expect("error while building VoicePilot AI")
        .run(|_app_handle, event| {
            if let tauri::RunEvent::Exit = event {
                let _ = local_runtime::stop_server();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_command_cancel_epoch_invalidates_in_flight_work_without_invalidating_new_work() {
        assert!(voice_command_epoch_matches(7, 7));
        assert!(!voice_command_epoch_matches(7, 8));
        assert!(voice_command_epoch_matches(8, 8));
    }

    #[test]
    fn clipboard_accepts_windows_plain_text_alias_formats_but_rejects_rich_content() {
        assert!(clipboard_formats_are_text_only(&[13]));
        assert!(clipboard_formats_are_text_only(&[1, 13, 16]));
        assert!(clipboard_formats_are_text_only(&[7, 13]));
        assert!(!clipboard_formats_are_text_only(&[]));
        assert!(!clipboard_formats_are_text_only(&[13, 49321])); // registered HTML/RTF-like format
        assert!(!clipboard_formats_are_text_only(&[13, 8])); // bitmap/DIB
        assert!(!clipboard_formats_are_text_only(&[13, 15])); // file drop
    }

    #[test]
    fn excel_row_parser_preserves_empty_columns_without_shifting_values() {
        assert_eq!(
            parse_excel_row_values("日期，项目，，备注").unwrap(),
            vec!["日期", "项目", "", "备注"]
        );
        assert_eq!(
            parse_excel_row_values("A,,C").unwrap(),
            vec!["A", "", "C"]
        );
        assert_eq!(
            parse_excel_row_values("，日期，项目").unwrap(),
            vec!["日期", "项目"]
        );
        assert_eq!(
            parse_excel_row_values("：日期，项目").unwrap(),
            vec!["日期", "项目"]
        );
    }

    #[test]
    fn excel_row_parser_rejects_empty_or_oversized_rows() {
        assert!(parse_excel_row_values("，，").is_err());
        assert!(parse_excel_row_values(&vec!["x"; 51].join(",")).is_err());
        assert!(parse_excel_row_values(&"x".repeat(1999)).is_err());
        assert!(parse_excel_row_values("A,\nB").is_err());
    }

    #[test]
    fn excel_sheet_navigation_requires_an_explicit_direction_and_target() {
        assert_eq!(excel_sheet_navigation_direction("Excel切换到下一个工作表"), Some(true));
        assert_eq!(excel_sheet_navigation_direction("Excel下一张工作表"), Some(true));
        assert_eq!(excel_sheet_navigation_direction("Excel切换到上一个工作表"), Some(false));
        assert_eq!(excel_sheet_navigation_direction("Excel上一张工作表"), Some(false));
        assert_eq!(excel_sheet_navigation_direction("Excel录入下一个工作表"), None);
        assert_eq!(excel_sheet_navigation_direction("Excel保存工作簿"), None);
    }

    #[test]
    fn excel_process_name_is_matched_case_insensitively() {
        assert!(is_excel_process_name("EXCEL.EXE"));
        assert!(is_excel_process_name("excel.exe"));
        assert!(!is_excel_process_name("excel-helper.exe"));
        assert!(!is_excel_process_name("chrome.exe"));
    }

    #[test]
    fn wechat_process_family_accepts_supported_desktop_processes() {
        assert!(is_wechat_process_name("WeChat.exe"));
        assert!(is_wechat_process_name("Weixin.exe"));
        assert!(is_wechat_process_name("WeChatAppEx.exe"));
        assert!(is_wechat_process_name("WeChatApp.exe"));
        assert!(!is_wechat_process_name("chrome.exe"));
        assert!(!is_wechat_process_name("wechat-helper.exe"));
    }

    #[test]
    fn browser_tab_switch_phrases_are_not_misrouted_to_window_activation() {
        assert!(is_browser_tab_navigation_command("切换到下一个标签"));
        assert!(is_browser_tab_navigation_command("切换到上一个标签页"));
        assert!(is_browser_tab_navigation_command("切换标签"));
        assert!(!is_browser_tab_navigation_command("切换到微信"));
        assert!(!is_browser_tab_navigation_command("切换到 Excel"));
        assert!(!is_browser_tab_navigation_command("切换到浏览器标签"));
    }

    #[test]
    fn voice_query_trims_asr_sentence_punctuation_without_changing_urls() {
        assert_eq!(trim_voice_trailing_punctuation("https://example.com。"), "https://example.com");
        assert_eq!(trim_voice_trailing_punctuation("今天的 AI 新闻！"), "今天的 AI 新闻");
        assert_eq!(trim_voice_trailing_punctuation("张三"), "张三");
    }

    #[test]
    fn wechat_contact_search_extracts_only_explicit_search_phrases() {
        assert_eq!(parse_wechat_contact_search("微信搜索张三"), Some("张三"));
        assert_eq!(parse_wechat_contact_search("搜索微信联系人张三"), Some("张三"));
        assert_eq!(parse_wechat_contact_search("搜索微信好友周七"), Some("周七"));
        assert_eq!(parse_wechat_contact_search("在微信搜索张三"), Some("张三"));
        assert_eq!(parse_wechat_contact_search("帮我在微信中搜索王五"), Some("王五"));
        assert_eq!(parse_wechat_contact_search("微信搜索联系人赵六"), Some("赵六"));
        assert_eq!(parse_wechat_contact_search("搜索微信好友周七"), Some("周七"));
        assert_eq!(parse_wechat_contact_search("在微信里搜索产品讨论群"), Some("产品讨论群"));
        assert_eq!(parse_wechat_contact_search("搜索微信联系人李四"), Some("李四"));
        assert_eq!(parse_wechat_contact_search("微信中搜索张三联系人"), Some("张三"));
        assert_eq!(parse_wechat_contact_search("微信搜索：张三。"), Some("张三"));
        assert_eq!(parse_wechat_contact_search("微信搜索张三联系人。"), Some("张三"));
        assert_eq!(parse_wechat_contact_search("微信里搜索联系人：张三"), Some("张三"));
        assert_eq!(parse_wechat_contact_search("在微信中查找好友李四"), Some("李四"));
        assert_eq!(parse_wechat_contact_search("在微信里搜索，产品讨论群！"), Some("产品讨论群"));
        assert_eq!(parse_wechat_contact_search("微信搜索"), None);
        assert_eq!(parse_wechat_contact_search("微信搜索不要删除文件"), None);
        assert_eq!(parse_wechat_contact_search("打开微信"), None);
    }

    #[test]
    fn wechat_sends_only_when_the_user_explicitly_requests_it() {
        assert_eq!(split_explicit_send_suffix("下午三点开会然后发送"), ("下午三点开会", true));
        assert_eq!(split_explicit_send_suffix("请把文件发我并发送"), ("请把文件发我", true));
        assert_eq!(split_explicit_send_suffix("下午三点开会"), ("下午三点开会", false));
        assert_eq!(split_explicit_send_suffix("发送出去"), ("", true));
    }

    #[test]
    fn current_wechat_chat_message_commands_are_parsed_without_recipient_name() {
        assert!(is_wechat_message_intent("发消息你好"));
        assert!(is_wechat_message_intent("发送消息：今晚七点见"));
        assert_eq!(parse_wechat_current_chat_message("发消息：你好，明天见"), Some(("你好，明天见", false)));
        assert_eq!(parse_wechat_current_chat_message("发送消息：今晚七点见然后发送"), Some(("今晚七点见", true)));
        assert_eq!(parse_wechat_current_chat_message("给他发消息：我到了"), Some(("我到了", false)));
        assert_eq!(parse_wechat_current_chat_message("你好"), None);
        assert!(is_wechat_send_current_draft_command("发送"));
        assert!(!is_wechat_send_current_draft_command("发送消息：你好"));
    }

    #[test]
    fn wechat_reply_and_send_commands_handle_asr_punctuation() {
        assert_eq!(parse_wechat_current_chat_message("回复：好的，明天见。"), Some(("好的，明天见。", false)));
        assert_eq!(parse_wechat_current_chat_message("继续对话：我已经到了，然后发送。"), Some(("我已经到了", true)));
        assert_eq!(parse_wechat_current_chat_message("回消息：收到。"), Some(("收到。", false)));
        assert!(is_wechat_message_intent("继续对话"));
        assert!(is_wechat_send_current_draft_command("发送。"));
        assert!(is_wechat_read_message_command("读一下对方回复"));
        assert!(is_wechat_read_message_command("对方回消息了"));
        assert_eq!(parse_wechat_current_chat_message("对方回复了什么"), None);
        assert!(is_wechat_followup_prompt("继续对话。"));
        assert!(is_wechat_followup_prompt("发消息"));
        assert!(is_wechat_contact_change_prompt("换人"));
        assert!(is_wechat_contact_change_prompt("换人继续对话"));
        assert_eq!(parse_wechat_named_recipient("给张三发消息：你好"), Some("张三"));
        assert_eq!(parse_wechat_named_recipient("请给李四发消息：收到"), Some("李四"));
        assert_eq!(parse_wechat_named_recipient("我给王五发消息：我到了"), Some("王五"));
        assert_eq!(parse_wechat_named_recipient("给他发消息：我到了"), None);
        assert_eq!(parse_wechat_named_recipient("回复：我到了"), None);
    }

    #[test]
    fn wechat_contact_switch_is_not_a_desktop_window_switch() {
        assert_eq!(parse_wechat_contact_switch("微信切换到张三"), Some("张三"));
        assert_eq!(parse_wechat_contact_switch("切换到联系人李四"), Some("李四"));
        assert_eq!(parse_wechat_contact_switch("切换到好友产品讨论群"), Some("产品讨论群"));
        assert_eq!(parse_wechat_contact_switch("切换到张三的聊天"), Some("张三"));
        assert_eq!(parse_wechat_contact_switch("切换到微信"), None);
        assert_eq!(parse_wechat_contact_switch("切换到Word"), None);
        assert_eq!(parse_wechat_contact_switch("切换到Chrome"), None);
        assert_eq!(parse_wechat_contact_switch("切换到上一个标签"), None);
        assert!(!is_browser_voice_command("搜索微信联系人张三"));
        assert!(is_browser_voice_command("搜索微信使用教程"));
    }

    #[test]
    fn natural_button_click_requires_a_specific_target() {
        assert_eq!(spoken_control_click_target("点击搜索按钮"), Some(("搜索".into(), "button".into())));
        assert_eq!(spoken_control_click_target("请单击刷新按钮"), Some(("刷新".into(), "button".into())));
        assert_eq!(spoken_control_click_target("请帮我点击一下保存按钮"), Some(("保存".into(), "button".into())));
        assert_eq!(spoken_control_click_target("点击搜索框"), Some(("搜索".into(), "edit".into())));
        assert_eq!(spoken_control_click_target("点击输入框"), Some(("输入".into(), "edit".into())));
        assert_eq!(spoken_control_click_target("点击文本框"), Some(("文本".into(), "edit".into())));
        assert_eq!(spoken_control_click_target("点击文件菜单项"), Some(("文件".into(), "menuitem".into())));
        assert_eq!(spoken_control_click_target("点击同意复选框"), Some(("同意".into(), "checkbox".into())));
        assert_eq!(spoken_control_click_target("点击 OpenAI 官网链接"), Some(("OpenAI 官网".into(), "hyperlink".into())));
        assert_eq!(spoken_control_click_target("点击"), None);
        assert_eq!(spoken_control_click_target("确认点击搜索按钮"), None);
        assert_eq!(spoken_control_click_target("不要点击搜索按钮"), None);
        assert_eq!(spoken_control_click_target("别点删除按钮"), None);
        assert_eq!(spoken_control_click_target("点击搜索按钮然后删除文件"), None);
    }

    #[test]
    fn voice_pointer_clicks_require_explicit_mouse_action() {
        assert_eq!(pointer_click_action("鼠标左键单击"), Some(("left", 1)));
        assert_eq!(pointer_click_action("鼠标右键点击"), Some(("right", 1)));
        assert_eq!(pointer_click_action("鼠标双击"), Some(("left", 2)));
        assert_eq!(pointer_click_action("左键单击"), Some(("left", 1)));
        assert_eq!(pointer_click_action("右键点击"), Some(("right", 1)));
        assert_eq!(pointer_click_action("打开浏览器"), None);
        assert_eq!(pointer_click_action("点击"), None);
    }

    #[test]
    fn voice_pointer_directions_are_recognized_and_bounded() {
        assert_eq!(pointer_move_delta("鼠标向左移动"), Some((-100, 0)));
        assert_eq!(pointer_move_delta("鼠标向右移动一点"), Some((35, 0)));
        assert_eq!(pointer_move_delta("鼠标向上移动"), Some((0, -100)));
        assert_eq!(pointer_move_delta("鼠标向下移动"), Some((0, 100)));
        assert_eq!(pointer_move_delta("打开浏览器"), None);
    }

    #[test]
    fn generic_scroll_phrases_are_directional_and_bounded() {
        assert_eq!(scroll_direction("向上滚动"), Some(-3));
        assert_eq!(scroll_direction("页面往下滚动"), Some(3));
        assert_eq!(scroll_direction("向上翻页"), Some(-3));
        assert_eq!(scroll_direction("鼠标滚轮"), Some(3));
        assert_eq!(scroll_direction("打开浏览器"), None);
        assert_eq!(scroll_direction("滚动到顶部"), None);
    }

    #[test]
    fn browser_search_routing_respects_an_explicit_other_app_target() {
        assert!(!is_browser_voice_command("微信搜索张三"));
        assert!(!is_browser_voice_command("帮我在微信里搜索张三"));
        assert!(!is_browser_voice_command("excel搜索当前工作表"));
        assert!(is_browser_voice_command("搜索微信使用教程"));
        assert!(is_browser_voice_command("浏览器搜索微信使用教程"));
        assert!(is_browser_voice_command("搜索天气"));
        assert!(is_browser_voice_command("刷新"));
    }

    #[test]
    fn cross_app_guard_catches_implicit_data_handoffs() {
        assert!(contains_multiple_app_groups("搜索网页商品，把价格发给微信里的张三"));
        assert!(contains_multiple_app_groups("把网页上的金额记到 Excel"));
        assert!(contains_multiple_app_groups("copy the webpage result to Excel"));
    }

    #[test]
    fn unsupported_apps_are_not_silently_mapped_into_supported_workflows() {
        assert!(contains_unsupported_workflow_app("浏览器搜索信息，然后在 Word 中整理"));
        assert!(contains_unsupported_workflow_app("微信发消息，然后 Outlook 发邮件"));
        assert!(!contains_unsupported_workflow_app("浏览器搜索商品，然后记录到 Excel"));
    }

    #[test]
    fn cross_app_guard_does_not_block_single_app_tasks_or_search_terms() {
        assert!(!contains_multiple_app_groups("打开浏览器搜索微信使用教程"));
        assert!(!contains_multiple_app_groups("在微信里搜索张三并发给他"));
        assert!(!contains_multiple_app_groups("打开 Excel，录入今天的金额"));
        assert!(!contains_multiple_app_groups("微信发消息：我在浏览器上看到了 Excel 的数据"));
        assert!(contains_multiple_app_groups("浏览器搜索商品然后微信发消息：商品价格是 20"));
    }

    #[test]
    fn reverse_tab_phrases_are_explicit_and_bounded() {
        assert!(is_reverse_tab_command("上一个输入框"));
        assert!(is_reverse_tab_command("前一个控件"));
        assert!(!is_reverse_tab_command("删除上一个字符"));
        assert!(!is_reverse_tab_command("上一个标签"));
    }

    #[test]
    fn browser_navigation_phrases_route_to_browser_handler() {
        for phrase in ["切换到上一个标签", "切换到下一个标签", "网页滚动到顶部", "网页滚动到底部"] {
            assert!(is_browser_voice_command(phrase), "{phrase}");
        }
        assert!(!is_browser_voice_command("微信搜索张三"));
    }

    #[test]
    fn browser_process_allowlist_is_case_insensitive_and_restrictive() {
        assert!(is_supported_browser_process("chrome.exe"));
        assert!(is_supported_browser_process("MSEDGE.EXE"));
        assert!(is_supported_browser_process("firefox.exe"));
        assert!(!is_supported_browser_process("notepad.exe"));
        assert!(!is_supported_browser_process("微信.exe"));
    }

    #[test]
    fn excel_entry_requires_a_named_accessible_worksheet_cell() {
        assert!(is_supported_excel_cell_focus("DataItem", "A1"));
        assert!(is_supported_excel_cell_focus("Cell", "B12"));
        assert!(is_supported_excel_cell_focus("数据项", "C3"));
        assert!(is_supported_excel_cell_focus("单元格", "D4"));
        assert!(!is_supported_excel_cell_focus("Edit", "Formula Bar"));
        assert!(!is_supported_excel_cell_focus("Edit", "Search"));
        assert!(!is_supported_excel_cell_focus("DataItem", ""));
        assert!(!is_supported_excel_cell_focus("DataItem", &"x".repeat(81)));
    }

    #[test]
    fn wechat_search_accepts_only_wechat_process_family_and_edit_controls() {
        assert!(is_wechat_process_name("WeChat.exe"));
        assert!(is_wechat_process_name("WeChatAppEx.exe"));
        assert!(is_wechat_process_name("Weixin.exe"));
        assert!(!is_wechat_process_name("chrome.exe"));
        assert!(is_supported_edit_control_type("Edit"));
        assert!(is_supported_edit_control_type("编辑"));
        assert!(is_supported_edit_control_type("文本框"));
        assert!(!is_supported_edit_control_type("Document"));
        assert!(!is_supported_edit_control_type("Button"));
    }

    #[test]
    fn text_control_classifier_rejects_non_editable_text_labels() {
        assert!(is_supported_text_control_type("Edit"));
        assert!(is_supported_text_control_type("编辑"));
        assert!(is_supported_text_control_type("Document"));
        assert!(is_supported_text_control_type("文档"));
        assert!(!is_supported_text_control_type("Text"));
        assert!(!is_supported_text_control_type("文本"));
        assert!(!is_supported_text_control_type("Button"));
    }

    #[test]
    fn public_website_url_policy_blocks_unsafe_targets() {
        assert!(validate_public_web_url("https://example.com/path").is_ok());
        assert!(validate_public_web_url("http://example.org").is_ok());
        assert!(validate_public_web_url("javascript:alert(1)").is_err());
        assert!(validate_public_web_url("file:///C:/Windows/win.ini").is_err());
        assert!(validate_public_web_url("https://user:pass@example.com").is_err());
        assert!(validate_public_web_url("http://localhost:3000").is_err());
        assert!(validate_public_web_url("http://127.0.0.1").is_err());
        assert!(validate_public_web_url("http://192.168.1.1").is_err());
        assert!(validate_public_web_url("http://10.0.0.1").is_err());
        assert!(validate_public_web_url("http://[::1]").is_err());
        assert!(validate_public_web_url("https://printer.local").is_err());
    }

    #[test]
    fn website_open_requires_explicit_confirmation() {
        let result = open_website("https://example.com".into(), false);
        assert!(result.is_err());
    }

    #[test]
    fn shell_commands_are_never_allowed() {
        let result = evaluate_action_proposal(ActionProposal {
            action_id: "test-shell".into(),
            kind: ActionKind::ShellCommand,
            description: "run something".into(),
        }).expect("policy evaluation should return a decision");
        assert!(!result.allowed_for_review);
        assert!(!result.executable);
        assert!(result.requires_user_confirmation);
    }

    #[test]
    fn supported_proposals_are_review_only() {
        let result = evaluate_action_proposal(ActionProposal {
            action_id: "test-file".into(),
            kind: ActionKind::CreateTextFile,
            description: "create a draft note".into(),
        }).expect("policy evaluation should return a decision");
        assert!(result.allowed_for_review);
        assert!(!result.executable);
        assert!(result.requires_user_confirmation);
    }

    #[test]
    fn empty_descriptions_are_rejected() {
        let result = evaluate_action_proposal(ActionProposal {
            action_id: "test-empty".into(),
            kind: ActionKind::ReadFile,
            description: "   ".into(),
        });
        assert!(result.is_err());
    }

    #[test]
    fn model_names_are_restricted_to_safe_characters() {
        assert!(valid_model_name("qwen2.5:3b"));
        assert!(valid_model_name("llama3.2"));
        assert!(!valid_model_name("../remote"));
        assert!(!valid_model_name(""));
    }

    #[test]
    fn image_payload_validation_rejects_invalid_data_and_types() {
        let png = BASE64.encode(b"\x89PNG\r\n\x1a\nminimal");
        let jpeg = BASE64.encode([0xff, 0xd8, 0xff, 0xd9]);
        let webp = BASE64.encode(b"RIFFxxxxWEBP");
        assert!(valid_image_payload(&png, "image/png"));
        assert!(valid_image_payload(&jpeg, "image/jpeg"));
        assert!(valid_image_payload(&webp, "image/webp"));
        assert!(!valid_image_payload(&png, "image/jpeg"));
        assert!(!valid_image_payload("YWJj", "image/png"));
        assert!(!valid_image_payload("not base64!", "image/png"));
        assert!(!valid_image_payload("", "image/png"));
        assert!(!valid_image_payload("abc", "image/png"));
        let too_large = BASE64.encode(vec![0u8; 15 * 1024 * 1024 + 1]);
        assert!(!valid_image_payload(&too_large, "image/png"));
    }

    #[test]
    fn ollama_status_detects_both_recommended_models() {
        let status = build_ollama_status(vec!["qwen2.5:3b".into(), "qwen2.5vl:3b".into(), "llama3.2:latest".into()]);
        assert!(status.available);
        assert!(status.text_model_installed);
        assert!(status.vision_model_installed);
        assert_eq!(status.installed_models.len(), 3);
        assert!(status.message.contains("Both recommended local models"));
    }

    #[test]
    fn ollama_status_reports_a_missing_vision_model() {
        let status = build_ollama_status(vec!["qwen2.5:3b".into()]);
        assert!(status.available);
        assert!(status.text_model_installed);
        assert!(!status.vision_model_installed);
        assert!(status.message.contains("still need to be installed"));
    }

    #[test]
    fn ollama_status_handles_an_empty_model_list() {
        let status = build_ollama_status(vec![]);
        assert!(status.available);
        assert!(!status.text_model_installed);
        assert!(!status.vision_model_installed);
        assert!(status.installed_models.is_empty());
        assert!(status.message.contains("not installed yet"));
    }

    #[test]
    fn plans_are_limited_and_validated() {
        let plan = TaskPlan {
            summary: "  Make a checklist  ".into(),
            steps: vec![PlanStep { title: " Step 1 ".into(), detail: " Draft it ".into() }],
        };
        let result = validate_plan(plan).unwrap();
        assert_eq!(result.summary, "Make a checklist");
        assert_eq!(result.steps[0].title, "Step 1");
    }

    #[test]
    fn empty_plans_are_rejected() {
        let plan = TaskPlan { summary: "Summary".into(), steps: vec![] };
        assert!(validate_plan(plan).is_err());
    }
}


#[cfg(test)]
mod cross_app_guard_tests {
    use super::contains_multiple_app_groups;

    #[test]
    fn blocks_requests_that_name_multiple_supported_apps() {
        assert!(contains_multiple_app_groups("先用浏览器搜索，再把结果填入 Excel"));
        assert!(contains_multiple_app_groups("打开微信，然后在 Word 写一份总结"));
    }

    #[test]
    fn allows_single_app_requests_and_multi_app_discussion() {
        assert!(!contains_multiple_app_groups("打开 Excel 并填写今天的日期"));
        assert!(!contains_multiple_app_groups("帮我解释一下浏览器和 Excel 有什么区别"));
    }

    #[test]
    fn only_blocks_multi_app_requests_that_describe_a_sequence() {
        assert!(contains_multiple_app_groups("先用浏览器搜索，再把结果填入 Excel"));
        assert!(contains_multiple_app_groups("打开微信，然后在 Word 写一份总结"));
        assert!(!contains_multiple_app_groups("比较一下微信和 Word 的优缺点"));
    }
}
