use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlSummary {
    pub name: String,
    pub control_type: String,
    pub automation_id: String,
    pub class_name: String,
    pub process_id: u32,
    pub is_enabled: bool,
    pub is_offscreen: bool,
    pub has_keyboard_focus: bool,
    pub is_password: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopControlContext {
    pub focused: ControlSummary,
    pub visible_controls: Vec<ControlSummary>,
}

fn normalize_control_query(query: &str) -> Result<String, String> {
    let normalized = query.trim();
    if normalized.is_empty() || normalized.chars().count() > 80 {
        return Err("请提供 1 到 80 个字符的控件名称。".into());
    }
    Ok(normalized.to_string())
}

fn limit_text(value: String, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

#[cfg(target_os = "windows")]
fn inspect_on_com_thread() -> Result<DesktopControlContext, String> {
    use uiautomation::UIAutomation;

    let automation = UIAutomation::new()
        .map_err(|_| "Windows UI Automation could not be initialized.".to_string())?;
    let element = automation.get_focused_element()
        .map_err(|_| "Windows UI Automation could not identify the focused control.".to_string())?;
    let focused = summarize_element(&element);
    let process_id = focused.process_id;

    // Enumerate only a shallow, bounded set of controls belonging to the focused app.
    // Never read ValuePattern contents; accessible names are treated as untrusted metadata.
    let visible_controls = if process_id > 0 {
        automation.create_matcher()
            .process_id(process_id)
            .depth(5)
            .timeout(1200)
            .find_all()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|control| {
                let summary = summarize_element(&control);
                (!summary.is_offscreen && (!summary.name.is_empty() || !summary.automation_id.is_empty()))
                    .then_some(summary)
            })
            .take(60)
            .collect()
    } else {
        Vec::new()
    };

    Ok(DesktopControlContext { focused, visible_controls })
}

#[cfg(target_os = "windows")]
fn summarize_element(element: &uiautomation::UIElement) -> ControlSummary {
    let is_password = element.is_password().unwrap_or(false);
    let name = if is_password {
        "[password field]".to_string()
    } else {
        limit_text(element.get_name().unwrap_or_default(), 120)
    };
    ControlSummary {
        name,
        control_type: limit_text(element.get_localized_control_type().unwrap_or_default(), 60),
        automation_id: limit_text(element.get_automation_id().unwrap_or_default(), 80),
        class_name: limit_text(element.get_classname().unwrap_or_default(), 80),
        process_id: element.get_process_id().unwrap_or_default(),
        is_enabled: element.is_enabled().unwrap_or(false),
        is_offscreen: element.is_offscreen().unwrap_or(true),
        has_keyboard_focus: element.has_keyboard_focus().unwrap_or(false),
        is_password,
    }
}

#[cfg(target_os = "windows")]
pub fn inspect_focused_control() -> Result<DesktopControlContext, String> {
    std::thread::spawn(inspect_on_com_thread)
        .join()
        .map_err(|_| "Windows UI Automation worker thread stopped unexpectedly.".to_string())?
}

#[cfg(not(target_os = "windows"))]
pub fn inspect_focused_control() -> Result<DesktopControlContext, String> {
    Err("Semantic UI Automation is available in the Windows desktop app only.".into())
}


pub fn is_low_risk_button_label(name: &str) -> bool {
    matches!(
        name.trim().to_lowercase().as_str(),
        "搜索" | "查找" | "刷新" | "展开" | "折叠" | "保存" |
        "search" | "find" | "refresh" | "expand" | "collapse" | "save"
    )
}

#[cfg(target_os = "windows")]
fn click_confirmed_button_on_com_thread(process_id: u32, query: String) -> Result<(), String> {
    use uiautomation::types::ControlType;
    use uiautomation::UIAutomation;

    let automation = UIAutomation::new()
        .map_err(|_| "Windows UI Automation could not be initialized.".to_string())?;
    let elements = automation.create_matcher()
        .process_id(process_id)
        .control_type(ControlType::Button)
        .depth(6)
        .timeout(0)
        .name(query.clone())
        .find_all()
        .map_err(|_| "没有找到名称完全匹配的按钮。".to_string())?;

    let mut candidates = elements.into_iter().filter(|element| {
        element.is_enabled().unwrap_or(false) && !element.is_offscreen().unwrap_or(true)
    });
    let target = candidates.next().ok_or_else(|| "没有找到可见且可用的匹配按钮。".to_string())?;
    if candidates.next().is_some() {
        return Err("找到多个同名按钮。为避免误操作，请先切换到目标更明确的窗口。".into());
    }
    let actual_name = target.get_name().unwrap_or_default();
    if actual_name.trim().is_empty() {
        return Err("目标按钮没有可验证的名称，已取消操作。".into());
    }
    if target.get_process_id().unwrap_or_default() != process_id
        || crate::window_inspection::foreground_process_id() != Some(process_id)
    {
        return Err("按钮所属应用或当前活动窗口已变化，本次操作已取消。".into());
    }
    if !target.is_enabled().unwrap_or(false) || target.is_offscreen().unwrap_or(true) {
        return Err("按钮状态已变化或不再可见，本次操作已取消。".into());
    }
    target.click().map_err(|_| "Windows 未能点击该按钮；没有确认操作结果。".to_string())
}

#[cfg(target_os = "windows")]
pub fn click_confirmed_safe_button(process_id: u32, query: String) -> Result<(), String> {
    if process_id == 0 {
        return Err("无法确认当前活动应用的进程。".into());
    }
    let query = normalize_control_query(&query)?;
    // The caller must use an explicit spoken confirmation phrase for this action.
    // Any uniquely named, visible, enabled button can be considered; the foreground
    // process and exact-name checks below still prevent ambiguous cross-window clicks.
    std::thread::spawn(move || click_confirmed_button_on_com_thread(process_id, query))
        .join()
        .map_err(|_| "Windows UI Automation worker thread stopped unexpectedly.".to_string())?
}

#[cfg(not(target_os = "windows"))]
pub fn click_confirmed_safe_button(_process_id: u32, _query: String) -> Result<(), String> {
    Err("控件操作仅支持 Windows 桌面版。".into())
}

#[cfg(target_os = "windows")]
fn find_named_controls_on_com_thread(process_id: u32, query: String) -> Result<Vec<ControlSummary>, String> {
    use uiautomation::UIAutomation;

    let automation = UIAutomation::new()
        .map_err(|_| "Windows UI Automation could not be initialized.".to_string())?;
    let elements = automation.create_matcher()
        .process_id(process_id)
        .depth(6)
        .timeout(0)
        .contains_name(query)
        .find_all()
        .map_err(|_| "没有找到符合名称的控件。".to_string())?;

    let mut matches = Vec::new();
    for element in elements {
        let summary = summarize_element(&element);
        if !summary.is_offscreen && summary.is_enabled
            && (!summary.name.is_empty() || !summary.automation_id.is_empty())
        {
            matches.push(summary);
        }
        if matches.len() >= 10 {
            break;
        }
    }
    Ok(matches)
}

#[cfg(target_os = "windows")]
pub fn find_named_controls(process_id: u32, query: String) -> Result<Vec<ControlSummary>, String> {
    if process_id == 0 {
        return Err("无法确认当前活动应用的进程。".into());
    }
    let query = normalize_control_query(&query)?;
    std::thread::spawn(move || find_named_controls_on_com_thread(process_id, query))
        .join()
        .map_err(|_| "Windows UI Automation worker thread stopped unexpectedly.".to_string())?
}

#[cfg(not(target_os = "windows"))]
pub fn find_named_controls(_process_id: u32, _query: String) -> Result<Vec<ControlSummary>, String> {
    Err("控件查找仅支持 Windows 桌面版。".into())
}

#[cfg(test)]
mod tests {
    use super::limit_text;

    #[test]
    fn low_risk_buttons_can_be_clicked_without_extra_confirmation() {
        assert!(super::is_low_risk_button_label("搜索"));
        assert!(super::is_low_risk_button_label("Refresh"));
        assert!(!super::is_low_risk_button_label("发送"));
        assert!(super::is_low_risk_button_label("保存"));
        assert!(super::is_low_risk_button_label("Save"));
        assert!(!super::is_low_risk_button_label("Submit"));
    }

    #[test]
    fn control_query_is_trimmed_and_length_bounded() {
        assert_eq!(super::normalize_control_query("  保存  ").unwrap(), "保存");
        assert!(super::normalize_control_query("").is_err());
        assert!(super::normalize_control_query(&"x".repeat(81)).is_err());
    }

    #[test]
    fn focused_control_text_is_bounded_without_splitting_unicode() {
        assert_eq!(limit_text("你好世界".into(), 2), "你好");
        assert_eq!(limit_text("button".into(), 20), "button");
    }
}
