use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};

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
    if plan.actions.is_empty() || plan.actions.len() > 6 {
        return Err("动作计划必须包含 1 到 6 个动作。".into());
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
        }
    }
    Ok(plan)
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
        if window_inspection::foreground_process_id() != Some(expected_process_id)
            || window_inspection::foreground_process_name().as_deref() != Some(expected_process_name.as_str())
        {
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
                let focused = ui_automation::inspect_focused_control()?;
                let kind = focused.focused.control_type.to_ascii_lowercase();
                let text_control = kind.contains("edit") || kind.contains("编辑")
                    || kind.contains("document") || kind.contains("文档");
                if focused.focused.process_id != expected_process_id
                    || !focused.focused.is_enabled || !focused.focused.has_keyboard_focus
                    || focused.focused.is_password || !text_control
                {
                    return Err(format!("第 {} 步没有确认到目标应用中已聚焦的普通文本框；已完成 {} 个动作，后续操作已停止。", index + 1, outcomes.len()));
                }
                // Only claim verification when the field was empty before typing and
                // UI Automation can read back the exact expected value afterwards.
                // Existing field contents are never copied into logs, model context, or speech.
                let can_verify = ui_automation::focused_text_value(expected_process_id)
                    .as_deref() == Some("");
                let mut message = crate::execute_voice_command(format!("输入{text}"))?;
                let verified = can_verify
                    && ui_automation::focused_text_value(expected_process_id).as_deref() == Some(text.as_str());
                if verified {
                    message.push_str(" 已验证输入框内容。");
                } else {
                    message.push_str(" 已发送键盘输入，但无法验证最终文本内容。");
                }
                AgentActionOutcome { action_type: "type_into_focused_control".into(), message, verified }
            }
        };
        if cancelled.load(Ordering::SeqCst) {
            return Err(format!("任务已停止；已完成 {} 个动作。", outcomes.len()));
        }
        if window_inspection::foreground_process_id() != Some(expected_process_id)
            || window_inspection::foreground_process_name().as_deref() != Some(expected_process_name.as_str())
        {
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
    fn rejects_more_than_six_actions() {
        let json = r#"{"schemaVersion":1,"summary":"too many","targetProcess":"chrome.exe","actions":[
            {"type":"type_into_focused_control","text":"1"},
            {"type":"type_into_focused_control","text":"2"},
            {"type":"type_into_focused_control","text":"3"},
            {"type":"type_into_focused_control","text":"4"},
            {"type":"type_into_focused_control","text":"5"},
            {"type":"type_into_focused_control","text":"6"},
            {"type":"type_into_focused_control","text":"7"}
        ]}"#;
        assert!(parse(json).is_err());
    }
}
