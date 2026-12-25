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


fn control_type_matches(expected: &str, actual: &str) -> bool {
    let expected = expected.trim().to_lowercase();
    let actual = actual.trim().to_lowercase();
    match expected.as_str() {
        "button" => actual.contains("button") || actual.contains("按钮"),
        "edit" => actual.contains("edit") || actual.contains("编辑") || actual.contains("输入"),
        "combobox" => actual.contains("combo") || actual.contains("组合框") || actual.contains("下拉"),
        "checkbox" => actual.contains("check") || actual.contains("复选"),
        "menuitem" => actual.contains("menu item") || actual.contains("菜单项"),
        "hyperlink" => actual.contains("hyperlink") || actual.contains("链接"),
        _ => false,
    }
}

#[cfg(target_os = "windows")]
fn click_named_control_on_com_thread(process_id: u32, query: String, expected_type: String) -> Result<(), String> {
    use uiautomation::{
        patterns::{UIExpandCollapsePattern, UIInvokePattern, UITogglePattern},
        UIAutomation,
    };
    let automation = UIAutomation::new()
        .map_err(|_| "Windows UI Automation could not be initialized.".to_string())?;
    let elements = automation.create_matcher()
        .process_id(process_id)
        .depth(6)
        .timeout(0)
        .name(query.clone())
        .find_all()
        .map_err(|_| "没有找到名称完全匹配的控件。".to_string())?;
    let mut candidates = elements.into_iter().filter(|element| {
        let summary = summarize_element(element);
        summary.is_enabled && !summary.is_offscreen
            && control_type_matches(&expected_type, &summary.control_type)
    });
    let target = candidates.next().ok_or_else(|| format!("没有找到可见、可用且类型为 {expected_type} 的同名控件。"))?;
    if candidates.next().is_some() {
        return Err("找到多个同名同类型控件。为避免误操作，请先缩小目标范围。".into());
    }
    let summary = summarize_element(&target);
    if summary.name.trim().is_empty() || summary.process_id != process_id
        || crate::window_inspection::foreground_process_id() != Some(process_id)
        || !summary.is_enabled || summary.is_offscreen
    {
        return Err("控件所属应用、可见状态或可用状态已变化，本次操作已取消。".into());
    }
    // Use the control's semantic UI Automation pattern instead of a blind
    // coordinate click. Edit controls receive focus; toggles, expanders and
    // invokable controls use their respective provider patterns.
    let action_result = match expected_type.as_str() {
        "edit" => target.set_focus(),
        "checkbox" => target.get_pattern::<UITogglePattern>()
            .and_then(|pattern| pattern.toggle()),
        "combobox" => target.get_pattern::<UIExpandCollapsePattern>()
            .and_then(|pattern| pattern.expand()),
        "button" | "menuitem" | "hyperlink" => target.get_pattern::<UIInvokePattern>()
            .and_then(|pattern| pattern.invoke()),
        _ => return Err("暂不支持这种控件操作。".into()),
    };
    action_result.map_err(|_| format!(
        "Windows 控件不支持所需的 {expected_type} 操作，或操作未能执行。没有改用坐标点击。"
    ))?;
    Ok(())
}

#[cfg(target_os = "windows")]
pub fn click_named_control(process_id: u32, query: String, expected_type: String) -> Result<(), String> {
    if process_id == 0 { return Err("无法确认当前活动应用的进程。".into()); }
    let query = normalize_control_query(&query)?;
    if !matches!(expected_type.as_str(), "button" | "edit" | "combobox" | "checkbox" | "menuitem" | "hyperlink") {
        return Err("暂不支持这种控件类型。".into());
    }
    std::thread::spawn(move || click_named_control_on_com_thread(process_id, query, expected_type))
        .join().map_err(|_| "Windows UI Automation worker thread stopped unexpectedly.".to_string())?
}

#[cfg(not(target_os = "windows"))]
pub fn click_named_control(_process_id: u32, _query: String, _expected_type: String) -> Result<(), String> {
    Err("控件操作仅支持 Windows 桌面版。".into())
}

#[cfg(target_os = "windows")]
pub fn click_named_button(process_id: u32, query: String) -> Result<(), String> {
    click_named_control(process_id, query, "button".into())
}

#[cfg(not(target_os = "windows"))]
pub fn click_named_button(process_id: u32, query: String) -> Result<(), String> {
    click_named_control(process_id, query, "button".into())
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
    fn control_type_matching_is_explicit_and_localized() {
        assert!(control_type_matches("button", "Button"));
        assert!(control_type_matches("button", "按钮"));
        assert!(control_type_matches("edit", "Edit"));
        assert!(control_type_matches("edit", "编辑"));
        assert!(control_type_matches("checkbox", "Check Box"));
        assert!(control_type_matches("checkbox", "复选框"));
        assert!(control_type_matches("menuitem", "Menu Item"));
        assert!(control_type_matches("hyperlink", "Hyperlink"));
        assert!(!control_type_matches("button", "Edit"));
        assert!(!control_type_matches("checkbox", "Text"));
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
