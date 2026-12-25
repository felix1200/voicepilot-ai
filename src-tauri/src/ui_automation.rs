use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FocusedControl {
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

fn limit_text(value: String, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

#[cfg(target_os = "windows")]
fn inspect_on_com_thread() -> Result<FocusedControl, String> {
    use uiautomation::UIAutomation;

    let automation = UIAutomation::new()
        .map_err(|_| "Windows UI Automation could not be initialized.".to_string())?;
    let element = automation.get_focused_element()
        .map_err(|_| "Windows UI Automation could not identify the focused control.".to_string())?;
    let is_password = element.is_password().unwrap_or(false);
    let name = if is_password {
        "[password field]".to_string()
    } else {
        limit_text(element.get_name().unwrap_or_default(), 160)
    };

    Ok(FocusedControl {
        name,
        control_type: limit_text(element.get_localized_control_type().unwrap_or_default(), 80),
        automation_id: limit_text(element.get_automation_id().unwrap_or_default(), 120),
        class_name: limit_text(element.get_classname().unwrap_or_default(), 120),
        process_id: element.get_process_id().unwrap_or_default(),
        is_enabled: element.is_enabled().unwrap_or(false),
        is_offscreen: element.is_offscreen().unwrap_or(true),
        has_keyboard_focus: element.has_keyboard_focus().unwrap_or(false),
        is_password,
    })
}

#[cfg(target_os = "windows")]
pub fn inspect_focused_control() -> Result<FocusedControl, String> {
    std::thread::spawn(inspect_on_com_thread)
        .join()
        .map_err(|_| "Windows UI Automation worker thread stopped unexpectedly.".to_string())?
}

#[cfg(not(target_os = "windows"))]
pub fn inspect_focused_control() -> Result<FocusedControl, String> {
    Err("Semantic UI Automation is available in the Windows desktop app only.".into())
}

#[cfg(test)]
mod tests {
    use super::limit_text;

    #[test]
    fn focused_control_text_is_bounded_without_splitting_unicode() {
        assert_eq!(limit_text("你好世界".into(), 2), "你好");
        assert_eq!(limit_text("button".into(), 20), "button");
    }
}
