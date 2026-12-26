use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};

fn window_identity_matches(actual_pid: u32, actual_name: &str, expected_pid: u32, expected_name: &str) -> bool {
    actual_pid == expected_pid && actual_name.eq_ignore_ascii_case(expected_name)
}

fn is_expected_foreground(process_id: u32, process_name: &str) -> bool {
    crate::window_inspection::foreground_window()
        .map(|window| window_identity_matches(window.process_id, &window.process_name, process_id, process_name))
        .unwrap_or(false)
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AgentActionPlan {
    pub schema_version: u8,
    pub summary: String,
    pub target_process: String,
    pub actions: Vec<AgentAction>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum AgentAction {
    FocusControl {
        control_name: String,
        control_type: String,
    },
    ClickControl {
        control_name: String,
        control_type: String,
    },
    TypeIntoFocusedControl {
        text: String,
    },
    PressKey {
        key: String,
    },
    Scroll {
        direction: String,
        amount: u8,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentActionOutcome {
    pub action_type: String,
    pub message: String,
    pub verified: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentExecutionResult {
    pub summary: String,
    pub completed_actions: usize,
    pub outcomes: Vec<AgentActionOutcome>,
    pub message: String,
}

fn has_positive_intent(task: &str, terms: &[&str]) -> bool {
    // Check the whole current clause, not an arbitrary 12-character window:
    // a long modifier between a negation and the action must not turn a refusal
    // into authorization. A later independent clause can still authorize its
    // own action (for example, "不要删除，但保存文档").
    const CLAUSE_BREAKS: &[char] = &['，', ',', '。', '.', '；', ';', '！', '!', '？', '?', '\n'];
    const CONTRAST_BREAKS: &[&str] = &["但是", "但", "不过", "而是", "but", "however"];
    const NEGATIONS: &[&str] = &["不要", "别", "不需要", "不必", "勿", "do not", "don't", "never", "not "];

    terms.iter().any(|term| {
        task.match_indices(term).any(|(index, _)| {
            let prefix = &task[..index];
            let clause_start = prefix.char_indices()
                .filter(|(_, character)| CLAUSE_BREAKS.contains(character))
                .map(|(index, character)| index + character.len_utf8())
                .max()
                .unwrap_or(0);
            let mut clause = &prefix[clause_start..];
            for contrast in CONTRAST_BREAKS {
                if let Some(i) = clause.rfind(contrast) {
                    clause = &clause[i + contrast.len()..];
                }
            }
            let normalized = clause.to_ascii_lowercase();
            !NEGATIONS.iter().any(|negation| normalized.contains(negation))
        })
    })
}

fn explicitly_authorized_sensitive_control(control_name: &str, user_task: &str) -> bool {
    let name = control_name.to_ascii_lowercase();
    let task = user_task.to_ascii_lowercase();
    let checks: [(&[&str], &[&str]); 5] = [
        (&["发送", "send"], &["发送", "send", "发给", "发消息"]),
        (&["删除", "移除", "delete", "remove", "trash"], &["删除", "移除", "delete", "remove"]),
        (&["提交", "submit"], &["提交", "submit"]),
        (&["保存", "save"], &["保存", "save"]),
        (&["支付", "付款", "pay", "purchase", "buy"], &["支付", "付款", "购买", "pay", "purchase", "buy"]),
    ];
    checks.iter().all(|(control_terms, task_terms)| {
        !control_terms.iter().any(|term| name.contains(*term))
            || has_positive_intent(&task, task_terms)
    })
}

pub fn validate_agent_plan(mut plan: AgentActionPlan) -> Result<AgentActionPlan, String> {
    if plan.schema_version != 1 {
        return Err("本地模型返回了不支持的动作计划版本。".into());
    }
    plan.summary = plan.summary.trim().to_string();
    plan.target_process = plan.target_process.trim().to_ascii_lowercase();
    if plan.summary.is_empty() || plan.summary.chars().count() > 200 {
        return Err("动作计划摘要无效或过长。".into());
    }
    if plan.target_process.is_empty() || plan.target_process.len() > 80
        || !plan.target_process.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
    {
        return Err("动作计划没有提供有效的目标进程名称。".into());
    }
    if plan.actions.is_empty() || plan.actions.len() > 12 {
        return Err("动作计划必须包含 1 到 12 个动作。".into());
    }

    for action in &mut plan.actions {
        match action {
            AgentAction::FocusControl { control_name, control_type } => {
                *control_name = control_name.trim().to_string();
                *control_type = control_type.trim().to_ascii_lowercase();
                if control_name.is_empty() || control_name.chars().count() > 80 || control_type != "edit" {
                    return Err("聚焦动作只允许指定名称明确的普通输入框。".into());
                }
            }
            AgentAction::ClickControl { control_name, control_type } => {
                *control_name = control_name.trim().to_string();
                *control_type = control_type.trim().to_ascii_lowercase();
                if control_name.is_empty() || control_name.chars().count() > 80
                    || !matches!(control_type.as_str(), "button" | "menuitem" | "hyperlink" | "checkbox" | "combobox")
                {
                    return Err("点击动作的控件名称或类型不在允许范围内。".into());
                }
            }
            AgentAction::TypeIntoFocusedControl { text } => {
                if text.is_empty() || text.chars().count() > 1998 {
                    return Err("输入文本必须为 1 到 2000 个字符。".into());
                }
            }
            AgentAction::Scroll { direction, amount } => {
                *direction = direction.trim().to_ascii_lowercase();
                if !matches!(direction.as_str(), "up" | "down") || !(1..=8).contains(amount) {
                    return Err("滚动方向必须是 up/down，滚动量必须为 1 到 8 格。".into());
                }
            }
            AgentAction::PressKey { key } => {
                *key = key.trim().to_ascii_lowercase();
                let common_key = matches!(key.as_str(), "tab" | "escape" | "page_up" | "page_down" | "up" | "down" | "left" | "right" | "home" | "end" | "enter");
                let common_shortcut = matches!(key.as_str(), "ctrl+a" | "ctrl+c" | "ctrl+v" | "ctrl+z" | "ctrl+f" | "ctrl+t");
                let explicit_cut_or_save = matches!(key.as_str(), "ctrl+x" | "ctrl+s");
                let excel_key = matches!(key.as_str(), "ctrl+page_up" | "ctrl+page_down");
                if !common_key && !common_shortcut && !explicit_cut_or_save && !excel_key {
                    return Err("按键动作不在允许范围内。".into());
                }
                if excel_key && plan.target_process != "excel.exe" {
                    return Err("工作表切换快捷键仅允许用于 Excel。".into());
                }
                if key == "ctrl+t" && !matches!(plan.target_process.as_str(), "chrome.exe" | "msedge.exe" | "firefox.exe" | "brave.exe" | "opera.exe") {
                    return Err("新建标签页快捷键仅允许用于浏览器。".into());
                }
            }
        }
    }
    Ok(plan)
}

#[cfg(target_os = "windows")]
fn press_navigation_key(process_id: u32, process_name: &str, key: &str) -> Result<String, String> {
    use enigo::{Direction, Enigo, Key, Keyboard, Settings};
    use crate::window_inspection;

    if !is_expected_foreground(process_id, process_name) {
        return Err("活动窗口已变化，本次按键没有发送。".into());
    }
    let key_value = match key {
        "tab" => Key::Tab,
        "escape" => Key::Escape,
        "page_up" | "ctrl+page_up" => Key::PageUp,
        "page_down" | "ctrl+page_down" => Key::PageDown,
        "enter" => Key::Return,
        "up" => Key::UpArrow,
        "down" => Key::DownArrow,
        "left" => Key::LeftArrow,
        "right" => Key::RightArrow,
        "home" => Key::Home,
        "end" => Key::End,
        "ctrl+a" => Key::A,
        "ctrl+c" => Key::C,
        "ctrl+v" => Key::V,
        "ctrl+x" => Key::X,
        "ctrl+z" => Key::Z,
        "ctrl+f" => Key::F,
        "ctrl+t" => Key::T,
        "ctrl+s" => Key::S,
        _ => return Err("不支持该导航按键。".into()),
    };
    if (key == "ctrl+page_up" || key == "ctrl+page_down") && !process_name.eq_ignore_ascii_case("excel.exe") {
        return Err("工作表切换快捷键仅允许用于 Excel。".into());
    }
    let mut enigo = Enigo::new(&Settings::default())
        .map_err(|error| format!("无法初始化键盘控制：{error}"))?;
    if key.starts_with("ctrl+") {
        enigo.key(Key::Control, Direction::Press).map_err(|e| e.to_string())?;
        let result = enigo.key(key_value, Direction::Click).map_err(|e| e.to_string());
        let release = enigo.key(Key::Control, Direction::Release).map_err(|e| e.to_string());
        result?;
        release?;
    } else {
        enigo.key(key_value, Direction::Click)
            .map_err(|error| format!("按键执行失败：{error}"))?;
    }
    if !is_expected_foreground(process_id, process_name) {
        return Err("按键已发出，但活动窗口随后发生变化；请检查当前应用状态。".into());
    }
    Ok(format!("已向当前应用发送 {} 导航按键。", key))
}

#[cfg(target_os = "windows")]
fn scroll_desktop(process_id: u32, process_name: &str, direction: &str, amount: u8) -> Result<String, String> {
    use enigo::{Axis, Enigo, Mouse, Settings};
    if !is_expected_foreground(process_id, process_name) {
        return Err("活动窗口已变化，本次滚动没有执行。".into());
    }
    let mut enigo = Enigo::new(&Settings::default())
        .map_err(|error| format!("无法初始化鼠标滚动：{error}"))?;
    let distance = i32::from(amount) * if direction == "down" { 1 } else { -1 };
    enigo.scroll(distance, Axis::Vertical)
        .map_err(|error| format!("鼠标滚动失败：{error}"))?;
    if !is_expected_foreground(process_id, process_name) {
        return Err("滚动事件已发送，但活动窗口随后发生变化；请检查当前界面。".into());
    }
    Ok(format!("已向当前窗口发送向{}滚动 {} 格的操作。", if direction == "down" { "下" } else { "上" }, amount))
}

#[cfg(not(target_os = "windows"))]
fn scroll_desktop(_process_id: u32, _process_name: &str, _direction: &str, _amount: u8) -> Result<String, String> {
    Err("鼠标滚动仅支持 Windows 桌面版。".into())
}

#[cfg(not(target_os = "windows"))]
fn press_navigation_key(_process_id: u32, _process_name: &str, _key: &str) -> Result<String, String> {
    Err("键盘导航仅支持 Windows 桌面版。".into())
}

#[cfg(target_os = "windows")]
pub fn execute_plan(
    plan: AgentActionPlan,
    user_task: String,
    expected_process_id: u32,
    expected_process_name: String,
    cancelled: &AtomicBool,
) -> Result<AgentExecutionResult, String> {
    use crate::{ui_automation, window_inspection};

    let mut outcomes = Vec::with_capacity(plan.actions.len());
    for (index, action) in plan.actions.iter().enumerate() {
        if cancelled.load(Ordering::SeqCst) {
            return Err(format!("任务已停止；已完成 {} 个动作。", outcomes.len()));
        }
        if !is_expected_foreground(expected_process_id, &expected_process_name) {
            return Err(format!("执行第 {} 步前，活动窗口已变化；已完成 {} 个动作，后续操作已停止。", index + 1, outcomes.len()));
        }

        let outcome = match action {
            AgentAction::FocusControl { control_name, control_type } => {
                let message = ui_automation::click_named_control(
                    expected_process_id, control_name.clone(), control_type.clone()
                )?;
                let focused = ui_automation::inspect_focused_control()?;
                if focused.focused.process_id != expected_process_id
                    || !focused.focused.has_keyboard_focus
                    || !focused.focused.name.eq_ignore_ascii_case(control_name)
                {
                    return Err(format!("第 {} 步未能验证输入框焦点；已完成 {} 个动作，后续操作已停止。", index + 1, outcomes.len()));
                }
                AgentActionOutcome { action_type: "focus_control".into(), message, verified: true }
            }
            AgentAction::ClickControl { control_name, control_type } => {
                if !explicitly_authorized_sensitive_control(control_name, &user_task) {
                    return Err(format!("任务没有明确要求执行“{}”操作，因此已停止，未点击该控件。", control_name));
                }
                let message = ui_automation::click_named_control(
                    expected_process_id, control_name.clone(), control_type.clone()
                )?;
                // UIA Invoke confirms that the provider accepted the invocation, not the
                // business result (for example, message delivery or document saving).
                AgentActionOutcome { action_type: "click_control".into(), message, verified: false }
            }
            AgentAction::TypeIntoFocusedControl { text } => {
                let message = if expected_process_name.eq_ignore_ascii_case("excel.exe") {
                    ui_automation::set_focused_excel_cell_value(expected_process_id, text.clone())
                } else {
                    ui_automation::set_focused_text_value(expected_process_id, text.clone())
                }.map_err(|error| format!("第 {} 步输入失败；已完成 {} 个动作，后续操作已停止：{}", index + 1, outcomes.len(), error))?;
                AgentActionOutcome {
                    action_type: "type_into_focused_control".into(),
                    message,
                    verified: true,
                }
            }
            AgentAction::Scroll { direction, amount } => {
                let message = scroll_desktop(expected_process_id, &expected_process_name, direction, *amount)?;
                AgentActionOutcome {
                    action_type: "scroll".into(),
                    message,
                    verified: false,
                }
            }
            AgentAction::PressKey { key } => {
                if key == "ctrl+s" && !has_positive_intent(&user_task, &["保存", "save"]) {
                    return Err("只有在任务明确要求保存时，VoicePilot 才会执行保存快捷键。".into());
                }
                if key == "ctrl+x" && !has_positive_intent(&user_task, &["剪切", "cut"]) {
                    return Err("只有在任务明确要求剪切时，VoicePilot 才会执行剪切快捷键。".into());
                }
                let message = press_navigation_key(
                    expected_process_id, &expected_process_name, key
                )?;
                AgentActionOutcome {
                    action_type: "press_key".into(),
                    message,
                    verified: false,
                }
            }
        };
        if cancelled.load(Ordering::SeqCst) {
            return Err(format!("任务已停止；已完成 {} 个动作。", outcomes.len()));
        }
        if !is_expected_foreground(expected_process_id, &expected_process_name) {
            return Err(format!("第 {} 步执行后活动窗口发生变化；已完成 {} 个动作，后续操作已停止。", index + 1, outcomes.len() + 1));
        }
        outcomes.push(outcome);
    }

    let unverified = outcomes.iter().filter(|outcome| !outcome.verified).count();
    Ok(AgentExecutionResult {
        summary: plan.summary,
        completed_actions: outcomes.len(),
        outcomes,
        message: if unverified == 0 {
            "动作已执行，并完成可观察状态验证。".into()
        } else {
            format!("已执行 {} 个动作；其中 {} 个动作只能确认操作已发出，无法通用验证应用内的最终业务结果。", plan.actions.len(), unverified)
        },
    })
}

#[cfg(not(target_os = "windows"))]
pub fn execute_plan(
    _plan: AgentActionPlan,
    _user_task: String,
    _expected_process_id: u32,
    _expected_process_name: String,
    _cancelled: &AtomicBool,
) -> Result<AgentExecutionResult, String> {
    Err("桌面 Agent 执行仅支持 Windows。".into())
}

#[cfg(test)]
mod tests {
    use super::{validate_agent_plan, AgentActionPlan};

    fn parse(value: &str) -> Result<AgentActionPlan, String> {
        let plan: AgentActionPlan = serde_json::from_str(value)
            .map_err(|_| "invalid JSON".to_string())?;
        validate_agent_plan(plan)
    }

    #[test]
    fn foreground_identity_requires_pid_and_case_insensitive_process_match() {
        assert!(super::window_identity_matches(42, "Chrome.exe", 42, "chrome.exe"));
        assert!(!super::window_identity_matches(43, "chrome.exe", 42, "chrome.exe"));
        assert!(!super::window_identity_matches(42, "msedge.exe", 42, "chrome.exe"));
    }

    #[test]
    fn accepts_only_bounded_allowlisted_actions() {
        let json = r#"{
            "schemaVersion":1,
            "summary":"填写搜索框",
            "targetProcess":"chrome.exe",
            "actions":[
                {"type":"focus_control","controlName":"Search","controlType":"edit"},
                {"type":"type_into_focused_control","text":"weather"}
            ]
        }"#;
        assert!(parse(json).is_ok());
    }

    #[test]
    fn rejects_shell_or_unknown_action_types() {
        let json = r#"{"schemaVersion":1,"summary":"bad","targetProcess":"cmd.exe","actions":[{"type":"shell_command","command":"whoami"}]}"#;
        assert!(parse(json).is_err());
    }

    #[test]
    fn rejects_unknown_fields() {
        let json = r#"{"schemaVersion":1,"summary":"bad","targetProcess":"chrome.exe","unexpected":true,"actions":[{"type":"type_into_focused_control","text":"x"}]}"#;
        assert!(parse(json).is_err());
    }

    #[test]
    fn rejects_ambiguous_or_unsupported_control_types() {
        let json = r#"{"schemaVersion":1,"summary":"bad","targetProcess":"chrome.exe","actions":[{"type":"click_control","controlName":"Save","controlType":"any"}]}"#;
        assert!(parse(json).is_err());
    }

    #[test]
    fn sensitive_controls_require_matching_explicit_user_intent() {
        assert!(super::explicitly_authorized_sensitive_control("发送", "给张三发消息并发送"));
        assert!(!super::explicitly_authorized_sensitive_control("发送", "帮我写一条消息"));
        assert!(super::explicitly_authorized_sensitive_control("保存", "保存当前文档"));
        assert!(!super::explicitly_authorized_sensitive_control("删除", "整理一下这个文件夹"));
        assert!(!super::explicitly_authorized_sensitive_control("发送", "不要发送这条消息"));
        assert!(!super::explicitly_authorized_sensitive_control("发送", "请不要在检查收件人和消息内容之后执行发送操作"));
        assert!(!super::explicitly_authorized_sensitive_control("delete", "do not delete the file"));
        assert!(!super::explicitly_authorized_sensitive_control("delete", "please do not under any circumstances delete this file"));
        assert!(super::explicitly_authorized_sensitive_control("保存", "不要删除文件，但保存当前文档"));
        assert!(super::explicitly_authorized_sensitive_control("打开设置", "打开设置"));
    }

    #[test]
    fn excel_save_shortcut_requires_explicit_save_intent() {
        assert!(super::has_positive_intent("填写表格并保存", &["保存"]));
        assert!(!super::has_positive_intent("填写表格，不要保存", &["保存"]));
    }

    #[test]
    fn common_enter_and_shortcuts_work_across_apps() {
        let common = r#"{"schemaVersion":1,"summary":"常用快捷键","targetProcess":"chrome.exe","actions":[
            {"type":"press_key","key":"enter"},
            {"type":"press_key","key":"ctrl+a"},
            {"type":"press_key","key":"ctrl+c"},
            {"type":"press_key","key":"ctrl+v"},
            {"type":"press_key","key":"ctrl+z"},
            {"type":"press_key","key":"ctrl+f"},
            {"type":"press_key","key":"ctrl+t"}
        ]}"#;
        let excel = r#"{"schemaVersion":1,"summary":"切换工作表","targetProcess":"excel.exe","actions":[
            {"type":"press_key","key":"ctrl+page_down"},
            {"type":"press_key","key":"ctrl+page_up"}
        ]}"#;
        let non_excel = r#"{"schemaVersion":1,"summary":"不允许","targetProcess":"wechat.exe","actions":[{"type":"press_key","key":"ctrl+page_down"}]}"#;
        let browser_tab = r#"{"schemaVersion":1,"summary":"新建标签页","targetProcess":"chrome.exe","actions":[{"type":"press_key","key":"ctrl+t"}]}"#;
        let non_browser_tab = r#"{"schemaVersion":1,"summary":"不允许","targetProcess":"excel.exe","actions":[{"type":"press_key","key":"ctrl+t"}]}"#;
        assert!(parse(common).is_ok());
        assert!(parse(excel).is_ok());
        assert!(parse(non_excel).is_err());
        assert!(parse(browser_tab).is_ok());
        assert!(parse(non_browser_tab).is_err());
    }

    #[test]
    fn accepts_bounded_scroll_actions_and_rejects_invalid_values() {
        let valid = r#"{"schemaVersion":1,"summary":"向下滚动","targetProcess":"chrome.exe","actions":[{"type":"scroll","direction":"down","amount":3}]}"#;
        let zero = r#"{"schemaVersion":1,"summary":"滚动","targetProcess":"chrome.exe","actions":[{"type":"scroll","direction":"down","amount":0}]}"#;
        let too_many = r#"{"schemaVersion":1,"summary":"滚动","targetProcess":"chrome.exe","actions":[{"type":"scroll","direction":"up","amount":9}]}"#;
        let invalid_direction = r#"{"schemaVersion":1,"summary":"滚动","targetProcess":"chrome.exe","actions":[{"type":"scroll","direction":"sideways","amount":1}]}"#;
        assert!(parse(valid).is_ok());
        assert!(parse(zero).is_err());
        assert!(parse(too_many).is_err());
        assert!(parse(invalid_direction).is_err());
    }

    #[test]
    fn accepts_allowlisted_navigation_keys() {
        let json = r#"{"schemaVersion":1,"summary":"切换输入框","targetProcess":"chrome.exe","actions":[
            {"type":"press_key","key":"tab"},
            {"type":"press_key","key":"page_down"},
            {"type":"press_key","key":"escape"}
        ]}"#;
        assert!(parse(json).is_ok());
    }

    #[test]
    fn rejects_submission_and_destructive_keys() {
        for key in ["delete", "backspace", "control", "alt", "f12", "ctrl+w"] {
            let json = format!(r#"{{"schemaVersion":1,"summary":"不允许","targetProcess":"chrome.exe","actions":[{{"type":"press_key","key":"{key}"}}]}}"#);
            assert!(parse(&json).is_err(), "unexpectedly accepted {key}");
        }
    }

    #[test]
    fn accepts_twelve_bounded_actions() {
        let actions = (0..12)
            .map(|index| format!(r#"{{"type":"type_into_focused_control","text":"value {index}"}}"#))
            .collect::<Vec<_>>()
            .join(",");
        let json = format!(r#"{{"schemaVersion":1,"summary":"bounded form fill","targetProcess":"chrome.exe","actions":[{actions}]}}"#);
        assert!(parse(&json).is_ok());
    }

    #[test]
    fn rejects_more_than_twelve_actions() {
        let actions = (0..13)
            .map(|index| format!(r#"{{"type":"type_into_focused_control","text":"value {index}"}}"#))
            .collect::<Vec<_>>()
            .join(",");
        let json = format!(r#"{{"schemaVersion":1,"summary":"too many","targetProcess":"chrome.exe","actions":[{actions}]}}"#);
        assert!(parse(&json).is_err());
    }
}
