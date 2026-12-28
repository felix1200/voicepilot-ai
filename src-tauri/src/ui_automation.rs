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

/// WeChat versions may expose the search field as a custom UIA control rather
/// than the standard Edit control. Accept that only when its accessible
/// identity explicitly says "search"/"搜索"; a generic custom control is not
/// sufficient evidence that typing is safe.
pub fn is_wechat_search_control_summary(summary: &ControlSummary) -> bool {
    let kind = summary.control_type.to_ascii_lowercase();
    let identity = format!(
        "{} {} {}",
        summary.name, summary.automation_id, summary.class_name
    ).to_ascii_lowercase();
    let is_edit = kind.contains("edit") || kind.contains("编辑") || kind.contains("文本框");
    let is_named_search = identity.contains("search") || identity.contains("搜索");
    is_edit || is_named_search
}

/// A missing UIA value is not proof of a successful write, but it is not a
/// mismatch either: the caller must separately verify that focus stayed on
/// the identified search control and tell the user that visual confirmation
/// is still needed.
fn wechat_search_readback_is_consistent(actual: Option<&str>, expected: &str) -> bool {
    actual.map_or(true, |value| value == expected)
}

#[cfg(test)]
mod wechat_search_control_tests {
    use super::{is_wechat_search_control_summary, ControlSummary};

    fn control(name: &str, kind: &str, automation_id: &str) -> ControlSummary {
        ControlSummary {
            name: name.into(),
            control_type: kind.into(),
            automation_id: automation_id.into(),
            class_name: String::new(),
            process_id: 42,
            is_enabled: true,
            is_offscreen: false,
            has_keyboard_focus: true,
            is_password: false,
        }
    }

    #[test]
    fn accepts_standard_edit_search_fields() {
        assert!(is_wechat_search_control_summary(&control("搜索", "Edit", "")));
    }

    #[test]
    fn accepts_custom_controls_only_with_explicit_search_identity() {
        assert!(is_wechat_search_control_summary(&control("Search", "Custom", "")));
        assert!(is_wechat_search_control_summary(&control("", "Custom", "搜索输入框")));
        assert!(!is_wechat_search_control_summary(&control("工具栏", "Custom", "")));
    }

    #[test]
    fn missing_wechat_value_readback_is_not_mistaken_for_a_mismatch() {
        assert!(super::wechat_search_readback_is_consistent(Some("张三"), "张三"));
        assert!(super::wechat_search_readback_is_consistent(None, "张三"));
        assert!(!super::wechat_search_readback_is_consistent(Some("李四"), "张三"));
    }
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

fn excel_readback_matches(actual: &str, expected: &str) -> bool {
    actual == expected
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
pub fn focused_control_summary() -> Result<ControlSummary, String> {
    use std::{sync::mpsc, time::Duration};
    use uiautomation::UIAutomation;
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let result = (|| {
            let automation = UIAutomation::new()
                .map_err(|_| "Windows UI Automation could not be initialized.".to_string())?;
            let element = automation.get_focused_element()
                .map_err(|_| "Windows UI Automation could not identify the focused control.".to_string())?;
            Ok(summarize_element(&element))
        })();
        let _ = tx.send(result);
    });
    rx.recv_timeout(Duration::from_secs(2))
        .map_err(|_| "读取微信当前焦点超时（2 秒）。操作已停止，没有输入联系人名称；请检查微信窗口是否无响应。".to_string())?
}

#[cfg(not(target_os = "windows"))]
pub fn focused_control_summary() -> Result<ControlSummary, String> {
    Err("输入框焦点检查仅支持 Windows 桌面版。".into())
}

#[cfg(target_os = "windows")]
fn focus_unique_edit_control_on_com_thread(expected_process_id: u32) -> Result<ControlSummary, String> {
    use std::{thread, time::Duration};
    use uiautomation::UIAutomation;

    if expected_process_id == 0 {
        return Err("无法确认微信搜索输入框所属进程。".into());
    }

    // Ctrl+F has already been sent by the caller. The current keyboard-focus
    // element is the safest anchor; walking the entire WeChat UIA tree is slow
    // and can stall on newer custom-rendered WeChat controls.
    let foreground_pid = crate::window_inspection::foreground_process_id();
    let mut allowed_process_ids = vec![expected_process_id];
    if let Some(pid) = foreground_pid {
        if pid != 0 && !allowed_process_ids.contains(&pid) {
            allowed_process_ids.push(pid);
        }
    }

    let automation = UIAutomation::new()
        .map_err(|_| "Windows UI Automation could not be initialized.".to_string())?;
    let mut last_summary: Option<ControlSummary> = None;

    for attempt in 0..4 {
        if attempt > 0 {
            thread::sleep(Duration::from_millis(150));
        }
        let element = automation.get_focused_element()
            .map_err(|_| "按下微信搜索快捷键后，Windows 无法读取当前键盘焦点。".to_string())?;
        let summary = summarize_element(&element);
        let valid = allowed_process_ids.contains(&summary.process_id)
            && summary.is_enabled
            && summary.has_keyboard_focus
            && !summary.is_password
            && is_wechat_search_control_summary(&summary);
        last_summary = Some(summary.clone());

        if !valid {
            continue;
        }

        // Re-read the focused element immediately before returning. This
        // confirms the focus did not move while the control was inspected.
        let confirmed = automation.get_focused_element()
            .map_err(|_| "检查微信搜索框时无法再次读取键盘焦点。".to_string())?;
        let confirmed_summary = summarize_element(&confirmed);
        if confirmed_summary.process_id == summary.process_id
            && allowed_process_ids.contains(&confirmed_summary.process_id)
            && confirmed_summary.is_enabled
            && confirmed_summary.has_keyboard_focus
            && !confirmed_summary.is_password
            && is_wechat_search_control_summary(&confirmed_summary)
        {
            return Ok(confirmed_summary);
        }
    }

    if let Some(summary) = last_summary {
        return Err(format!(
            "微信快捷键后未能确认搜索框焦点（控件类型：{}，名称：{}，自动化标识：{}，进程：{}，已启用：{}，焦点：{}）。未输入搜索词。",
            summary.control_type,
            summary.name,
            summary.automation_id,
            summary.process_id,
            summary.is_enabled,
            summary.has_keyboard_focus
        ));
    }
    Err("微信当前没有可确认的搜索输入焦点；未输入搜索词。".into())
}

#[cfg(target_os = "windows")]
pub fn focus_unique_edit_control(expected_process_id: u32) -> Result<ControlSummary, String> {
    use std::{sync::mpsc, time::Duration};
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let _ = tx.send(focus_unique_edit_control_on_com_thread(expected_process_id));
    });
    rx.recv_timeout(Duration::from_secs(5))
        .map_err(|_| "定位并聚焦微信搜索框超时（5 秒）。为避免误输入，VoicePilot 已停止本次操作；请检查微信窗口。".to_string())?
}

#[cfg(not(target_os = "windows"))]
pub fn focus_unique_edit_control(_expected_process_id: u32) -> Result<ControlSummary, String> {
    Err("输入框焦点控制仅支持 Windows 桌面版。".into())
}

#[cfg(target_os = "windows")]
fn verify_focused_edit_value_on_com_thread(expected_process_id: u32, expected_value: String) -> Result<Option<String>, String> {
    use uiautomation::{patterns::UIValuePattern, UIAutomation};
    let automation = UIAutomation::new()
        .map_err(|_| "Windows UI Automation could not be initialized.".to_string())?;
    let element = automation.get_focused_element()
        .map_err(|_| "输入搜索词后无法重新读取微信焦点。".to_string())?;
    let summary = summarize_element(&element);
    if summary.process_id != expected_process_id || !summary.is_enabled
        || !summary.has_keyboard_focus || summary.is_password
        || !is_wechat_search_control_summary(&summary) {
        return Err("输入搜索词后，微信搜索框不再持有键盘焦点。".into());
    }
    if !crate::window_inspection::foreground_process_name().as_deref().is_some_and(|name| {
        matches!(name.to_ascii_lowercase().as_str(),
            "wechat.exe" | "weixin.exe" | "wechatappex.exe" | "wechatapp.exe")
    }) {
        return Err("输入后微信已不在前台；请检查搜索框。".into());
    }
    let value = element.get_pattern::<UIValuePattern>()
        .ok()
        .and_then(|pattern| pattern.get_value().ok());
    if !wechat_search_readback_is_consistent(value.as_deref(), &expected_value) {
        return Err("微信搜索框读回的内容与语音搜索词不一致；请检查搜索框。".into());
    }
    // None means this WeChat build keeps keyboard focus on the verified search
    // control but does not publish its text through UI Automation. The caller
    // must report that the input was sent but could not be read back.
    Ok(value)
}

#[cfg(target_os = "windows")]
fn set_focused_edit_text_value_on_com_thread(
    expected_process_id: u32,
    text: String,
) -> Result<String, String> {
    use uiautomation::{patterns::UIValuePattern, UIAutomation};

    if expected_process_id == 0 || text.is_empty() {
        return Err("微信搜索词为空或目标进程无效；没有写入文字。".into());
    }
    let automation = UIAutomation::new()
        .map_err(|_| "Windows UI Automation could not be initialized.".to_string())?;
    let element = automation.get_focused_element()
        .map_err(|_| "无法读取微信当前键盘焦点；没有写入搜索词。".to_string())?;
    let summary = summarize_element(&element);
    if summary.process_id != expected_process_id
        || !summary.is_enabled
        || !summary.has_keyboard_focus
        || summary.is_password
        || !is_wechat_search_control_summary(&summary)
        || !crate::window_inspection::foreground_process_name().as_deref().is_some_and(|name| {
            matches!(name.to_ascii_lowercase().as_str(),
                "wechat.exe" | "weixin.exe" | "wechatappex.exe" | "wechatapp.exe")
        })
    {
        return Err(format!(
            "搜索文字写入前焦点校验失败（控件：{}，类型：{}，进程：{}）；未写入。",
            summary.name, summary.control_type, summary.process_id
        ));
    }

    let pattern = element.get_pattern::<UIValuePattern>()
        .map_err(|_| "WECHAT_SEARCH_KEYBOARD_FALLBACK:当前微信搜索控件不支持 UI Automation 直接写值。".to_string())?;
    if pattern.is_readonly().unwrap_or(true) {
        return Err("微信搜索框被报告为只读；本次没有输入搜索词。".into());
    }
    pattern.set_value(&text)
        .map_err(|_| "WECHAT_SEARCH_KEYBOARD_FALLBACK:微信控件拒绝 UI Automation 直接写入。".to_string())?;
    let actual = match pattern.get_value() {
        Ok(value) => value,
        // Some WeChat custom search controls accept ValuePattern writes but do not
        // expose a readable value. Retry through verified keyboard focus instead.
        Err(_) => return Err("WECHAT_SEARCH_KEYBOARD_FALLBACK:微信搜索控件无法读回直接写入的内容。".into()),
    };
    if actual != text {
        return Err(format!(
            "微信搜索框读回内容与语音搜索词不一致（读回 {} 个字符，预期 {} 个字符）；后续操作已停止。",
            actual.chars().count(), text.chars().count()
        ));
    }
    if !crate::window_inspection::foreground_process_name().as_deref().is_some_and(|name| {
        matches!(name.to_ascii_lowercase().as_str(),
            "wechat.exe" | "weixin.exe" | "wechatappex.exe" | "wechatapp.exe")
    }) {
        return Err("写入后微信不再处于前台；请检查搜索框，后续操作已停止。".into());
    }
    Ok("已通过 Windows UI Automation 写入微信搜索词，并精确读回核验。".into())
}

#[cfg(target_os = "windows")]
pub fn set_focused_edit_text_value(
    expected_process_id: u32,
    text: String,
) -> Result<String, String> {
    use std::{sync::mpsc, time::Duration};
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let _ = tx.send(set_focused_edit_text_value_on_com_thread(expected_process_id, text));
    });
    rx.recv_timeout(Duration::from_secs(3))
        .map_err(|_| "向微信搜索框写入文字超时（3 秒）；请检查搜索框，未继续执行。".to_string())?
}

#[cfg(not(target_os = "windows"))]
pub fn set_focused_edit_text_value(_expected_process_id: u32, _text: String) -> Result<String, String> {
    Err("微信搜索框文本写入仅支持 Windows 桌面版。".into())
}

#[cfg(target_os = "windows")]
pub fn verify_focused_edit_value(expected_process_id: u32, expected_value: String) -> Result<Option<String>, String> {
    use std::{sync::mpsc, time::Duration};
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let _ = tx.send(verify_focused_edit_value_on_com_thread(expected_process_id, expected_value));
    });
    rx.recv_timeout(Duration::from_secs(2))
        .map_err(|_| "输入后核对微信搜索框超时（2 秒）。请检查搜索框是否已收到文字。".to_string())?
}

#[cfg(not(target_os = "windows"))]
pub fn verify_focused_edit_value(_expected_process_id: u32, _expected_value: String) -> Result<Option<String>, String> {
    Err("输入框内容验证仅支持 Windows 桌面版。".into())
}

#[cfg(target_os = "windows")]
pub fn inspect_focused_control() -> Result<DesktopControlContext, String> {
    std::thread::spawn(inspect_on_com_thread)
        .join()
        .map_err(|_| "Windows UI Automation worker thread stopped unexpectedly.".to_string())?
}

#[cfg(target_os = "windows")]
fn excel_cell_identity_is_supported(summary: &ControlSummary) -> bool {
    let kind = summary.control_type.to_ascii_lowercase();
    let name = summary.name.trim();
    let supported_kind = kind.contains("dataitem") || kind.contains("data item")
        || kind.contains("cell") || kind.contains("数据项") || kind.contains("单元格");
    !summary.is_password && !name.is_empty() && name.chars().count() <= 80 && supported_kind
}

#[cfg(target_os = "windows")]
fn verify_focused_excel_cell_value_on_com_thread(
    expected_process_id: u32,
    expected_value: String,
) -> Result<String, String> {
    use uiautomation::{
        patterns::{UILegacyIAccessiblePattern, UISpreadsheetItemPattern, UIValuePattern},
        UIAutomation,
    };

    let automation = UIAutomation::new()
        .map_err(|_| "Windows UI Automation could not be initialized.".to_string())?;
    let element = automation.get_focused_element()
        .map_err(|_| "无法读取 Excel 当前焦点单元格。".to_string())?;
    let summary = summarize_element(&element);
    if summary.process_id != expected_process_id
        || !summary.is_enabled
        || summary.is_offscreen
        || !summary.has_keyboard_focus
        || !excel_cell_identity_is_supported(&summary)
        || crate::window_inspection::foreground_process_id() != Some(expected_process_id)
        || !crate::window_inspection::foreground_process_name().as_deref().is_some_and(|name| name.eq_ignore_ascii_case("excel.exe"))
    {
        return Err("输入后无法再次确认 Excel 当前焦点仍是原工作表单元格；已停止后续输入。".into());
    }

    // Excel providers expose different patterns across versions. Accept only an
    // exact value readback; never infer success from the keyboard call itself.
    let value_pattern = element.get_pattern::<UIValuePattern>()
        .ok()
        .and_then(|pattern| pattern.get_value().ok());
    if value_pattern.as_deref().is_some_and(|actual| excel_readback_matches(actual, &expected_value)) {
        return Ok("已从 Excel 单元格 ValuePattern 读取并核对输入值。".into());
    }

    let formula_pattern = element.get_pattern::<UISpreadsheetItemPattern>()
        .ok()
        .and_then(|pattern| pattern.get_formula().ok());
    if formula_pattern.as_deref().is_some_and(|actual| excel_readback_matches(actual, &expected_value)) {
        return Ok("已从 Excel 单元格 SpreadsheetItemPattern 读取并核对输入值。".into());
    }

    // Some Office versions expose the cell text through the legacy accessibility
    // bridge even when ValuePattern is unavailable.
    let legacy_value = element.get_pattern::<UILegacyIAccessiblePattern>()
        .ok()
        .and_then(|pattern| pattern.get_value().ok());
    if legacy_value.as_deref().is_some_and(|actual| excel_readback_matches(actual, &expected_value)) {
        return Ok("已从 Excel 单元格 LegacyIAccessiblePattern 读取并核对输入值。".into());
    }

    if value_pattern.is_some() || formula_pattern.is_some() || legacy_value.is_some() {
        return Err("文字已发送到 Excel，但单元格读回内容与预期不完全一致；已停止后续输入，请检查当前单元格。".into());
    }
    Err("文字已发送到 Excel，但当前单元格未提供可用的 UI Automation 读回接口；无法确认写入结果，已停止后续输入。".into())
}

#[cfg(target_os = "windows")]
pub fn verify_focused_excel_cell_value(
    expected_process_id: u32,
    expected_value: String,
) -> Result<String, String> {
    std::thread::spawn(move || verify_focused_excel_cell_value_on_com_thread(expected_process_id, expected_value))
        .join()
        .map_err(|_| "Windows UI Automation worker thread stopped unexpectedly.".to_string())?
}

#[cfg(not(target_os = "windows"))]
pub fn verify_focused_excel_cell_value(_expected_process_id: u32, _expected_value: String) -> Result<String, String> {
    Err("Excel 单元格验证仅支持 Windows 桌面版。".into())
}



#[cfg(target_os = "windows")]
fn read_visible_text_on_com_thread(expected_process_id: u32) -> Result<String, String> {
    use uiautomation::{patterns::UITextPattern, UIAutomation};
    if expected_process_id == 0 || crate::window_inspection::foreground_process_id() != Some(expected_process_id) {
        return Err("浏览器活动窗口已变化，未读取网页内容。".into());
    }
    let automation = UIAutomation::new()
        .map_err(|_| "Windows UI Automation could not be initialized.".to_string())?;
    let elements = automation.create_matcher()
        .process_id(expected_process_id)
        .depth(9)
        .timeout(1500)
        .find_all()
        .map_err(|_| "无法读取浏览器可访问文本。".to_string())?;
    let mut output = String::new();
    let mut seen = std::collections::HashSet::new();
    for element in elements.into_iter().take(80) {
        let summary = summarize_element(&element);
        let kind = summary.control_type.to_ascii_lowercase();
        if summary.process_id != expected_process_id || summary.is_offscreen || summary.is_password
            || kind.contains("edit") || kind.contains("编辑") {
            continue;
        }
        let Ok(pattern) = element.get_pattern::<UITextPattern>() else { continue; };
        let Ok(ranges) = pattern.get_visible_ranges() else { continue; };
        for range in ranges.into_iter().take(4) {
            let Ok(text) = range.get_text(2400) else { continue; };
            let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
            if normalized.is_empty() || !seen.insert(normalized.clone()) { continue; }
            if !output.is_empty() { output.push('\n'); }
            output.push_str(&normalized);
            if output.chars().count() >= 12000 {
                output = output.chars().take(12000).collect();
                break;
            }
        }
        if output.chars().count() >= 12000 { break; }
    }
    if crate::window_inspection::foreground_process_id() != Some(expected_process_id) {
        return Err("读取网页内容期间浏览器活动窗口发生变化；已丢弃本次页面文本。".into());
    }
    Ok(output)
}

#[cfg(target_os = "windows")]
pub fn read_visible_text(expected_process_id: u32) -> Result<String, String> {
    std::thread::spawn(move || read_visible_text_on_com_thread(expected_process_id))
        .join()
        .map_err(|_| "Windows UI Automation text worker thread stopped unexpectedly.".to_string())?
}

#[cfg(not(target_os = "windows"))]
pub fn read_visible_text(_expected_process_id: u32) -> Result<String, String> {
    Err("网页可见文本读取仅支持 Windows 桌面版。".into())
}

#[cfg(target_os = "windows")]
fn set_focused_excel_cell_value_on_com_thread(expected_process_id: u32, text: String) -> Result<String, String> {
    use uiautomation::{patterns::UIValuePattern, UIAutomation};
    if text.is_empty() || text.chars().count() > 1998 { return Err("Excel 单元格内容必须为 1 到 1998 个字符。".into()); }
    let automation = UIAutomation::new().map_err(|_| "Windows UI Automation could not be initialized.".to_string())?;
    let element = automation.get_focused_element().map_err(|_| "无法识别 Excel 当前焦点单元格。".to_string())?;
    let summary = summarize_element(&element);
    if summary.process_id != expected_process_id || !summary.is_enabled || summary.is_offscreen || !summary.has_keyboard_focus
        || !excel_cell_identity_is_supported(&summary)
        || crate::window_inspection::foreground_process_id() != Some(expected_process_id)
        || !crate::window_inspection::foreground_process_name().as_deref().is_some_and(|name| name.eq_ignore_ascii_case("excel.exe")) {
        return Err("当前焦点不是已确认的 Excel 工作表单元格；没有写入内容。".into());
    }
    let pattern = match element.get_pattern::<UIValuePattern>() {
        Ok(pattern) => pattern,
        Err(_) => {
            // Some Excel builds expose the selected cell through the keyboard but
            // omit UIValuePattern. Use text entry only after the same PID/focus/cell
            // checks above, then require the existing Excel read-back verifier.
            use enigo::{Enigo, Keyboard, Settings};
            let mut enigo = Enigo::new(&Settings::default())
                .map_err(|e| format!("无法初始化 Excel 键盘输入：{e}"))?;
            enigo.text(&text).map_err(|e| format!("Excel 单元格输入失败：{e}"))?;
            return verify_focused_excel_cell_value(expected_process_id, text);
        }
    };
    if pattern.is_readonly().unwrap_or(true) { return Err("当前 Excel 单元格为只读状态。".into()); }
    let before = pattern.get_value().map_err(|_| "无法读取 Excel 单元格当前值。".to_string())?;
    if !before.is_empty() { return Err("当前 Excel 单元格已有内容。为避免覆盖，请先选择空白单元格。".into()); }
    pattern.set_value(&text).map_err(|_| "Windows 未能写入 Excel 单元格。".to_string())?;
    let actual = pattern.get_value().map_err(|_| "已尝试写入 Excel 单元格，但无法读回核验。".to_string())?;
    if actual != text { return Err("Excel 单元格读回值与预期不一致；后续动作已停止。".into()); }
    if crate::window_inspection::foreground_process_id() != Some(expected_process_id) { return Err("Excel 单元格已写入并读回，但活动窗口随后变化。".into()); }
    Ok("已将内容写入当前 Excel 单元格，并通过 ValuePattern 读回核验。".into())
}
#[cfg(target_os = "windows")]
pub fn set_focused_excel_cell_value(pid: u32, text: String) -> Result<String, String> {
    std::thread::spawn(move || set_focused_excel_cell_value_on_com_thread(pid, text))
        .join().map_err(|_| "Windows UI Automation worker thread stopped unexpectedly.".to_string())?
}
#[cfg(not(target_os = "windows"))]
pub fn set_focused_excel_cell_value(_pid: u32, _text: String) -> Result<String, String> {
    Err("Excel 单元格写入仅支持 Windows 桌面版。".into())
}

#[cfg(target_os = "windows")]
fn set_focused_text_value_on_com_thread(
    expected_process_id: u32,
    text: String,
) -> Result<String, String> {
    use uiautomation::{patterns::UIValuePattern, UIAutomation};

    let automation = UIAutomation::new()
        .map_err(|_| "Windows UI Automation could not be initialized.".to_string())?;
    let element = automation.get_focused_element()
        .map_err(|_| "无法识别当前获得焦点的输入框。".to_string())?;
    let summary = summarize_element(&element);
    let kind = summary.control_type.to_ascii_lowercase();
    let is_text_control = kind.contains("edit") || kind.contains("编辑")
        || kind.contains("document") || kind.contains("文档");
    if summary.process_id != expected_process_id || !summary.is_enabled
        || !summary.has_keyboard_focus || summary.is_password || !is_text_control
        || crate::window_inspection::foreground_process_id() != Some(expected_process_id)
    {
        return Err("活动窗口或输入框焦点已变化，本次没有输入文字。".into());
    }

    let pattern = element.get_pattern::<UIValuePattern>()
        .map_err(|_| "当前输入框不支持安全的文本值写入，本次没有输入。".to_string())?;
    if pattern.is_readonly().unwrap_or(true) {
        return Err("当前输入框为只读状态，本次没有输入。".into());
    }
    // To avoid silently replacing existing user content, this agent path only writes to
    // an empty field. UIA writes to the captured element itself, never to whichever
    // window happens to receive synthetic keyboard input during a focus race.
    if !pattern.get_value().map_err(|_| "无法确认输入框当前内容，本次没有输入。".to_string())?.is_empty() {
        return Err("目标输入框已有内容。为避免覆盖用户文字，请先清空输入框后重试。".into());
    }

    pattern.set_value(&text)
        .map_err(|_| "Windows 未能写入目标输入框。".to_string())?;
    let actual = pattern.get_value()
        .map_err(|_| "文字已提交给目标输入框，但无法读取回验证结果。".to_string())?;
    if actual != text {
        return Err("输入框内容与预期不一致，后续操作已停止。".into());
    }
    if crate::window_inspection::foreground_process_id() != Some(expected_process_id) {
        return Err("文字已写入原先确认的输入框，但活动窗口随后发生变化；后续操作已停止。".into());
    }
    Ok("已通过 Windows UI Automation 写入目标输入框，并验证文本内容。".into())
}

#[cfg(target_os = "windows")]
pub fn set_focused_text_value(expected_process_id: u32, text: String) -> Result<String, String> {
    std::thread::spawn(move || set_focused_text_value_on_com_thread(expected_process_id, text))
        .join()
        .map_err(|_| "Windows UI Automation worker thread stopped unexpectedly.".to_string())?
}

#[cfg(not(target_os = "windows"))]
pub fn set_focused_text_value(_expected_process_id: u32, _text: String) -> Result<String, String> {
    Err("安全文本输入仅支持 Windows 桌面版。".into())
}

#[cfg(not(target_os = "windows"))]
pub fn inspect_focused_control() -> Result<DesktopControlContext, String> {
    Err("Semantic UI Automation is available in the Windows desktop app only.".into())
}


fn is_supported_browser_process(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "chrome.exe" | "msedge.exe" | "firefox.exe" | "brave.exe"
            | "opera.exe" | "vivaldi.exe" | "arc.exe"
    )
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
fn click_named_control_on_com_thread(process_id: u32, query: String, expected_type: String) -> Result<String, String> {
    use std::{thread, time::Duration};
    use uiautomation::{
        patterns::{UIExpandCollapsePattern, UIInvokePattern, UITogglePattern},
        types::ExpandCollapseState,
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
        summary.name.trim().eq_ignore_ascii_case(&query)
            && summary.is_enabled && !summary.is_offscreen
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

    // Execute through the provider's semantic pattern, then verify observable state
    // where UI Automation exposes a reliable state property.
    match expected_type.as_str() {
        "edit" => {
            target.set_focus().map_err(|_| "输入框未能获得焦点。".to_string())?;
            thread::sleep(Duration::from_millis(80));
            if target.has_keyboard_focus().unwrap_or(false) {
                Ok(format!("已聚焦“{query}”输入框，并确认键盘焦点已转移。"))
            } else {
                Err("已请求聚焦输入框，但未检测到键盘焦点变化。".into())
            }
        }
        "checkbox" => {
            let pattern = target.get_pattern::<UITogglePattern>()
                .map_err(|_| "此复选框不支持 UI Automation Toggle 操作。".to_string())?;
            let before = pattern.get_toggle_state()
                .map_err(|_| "无法读取复选框原始状态，已取消操作。".to_string())?;
            pattern.toggle().map_err(|_| "复选框切换操作未能执行。".to_string())?;
            for _ in 0..6 {
                thread::sleep(Duration::from_millis(50));
                if let Ok(after) = pattern.get_toggle_state() {
                    if after != before {
                        return Ok(format!("已切换“{query}”复选框，并确认状态从 {before:?} 变为 {after:?}。"));
                    }
                }
            }
            Err("复选框切换已调用，但未观察到状态变化；请检查该控件是否由应用接管。".into())
        }
        "combobox" => {
            let pattern = target.get_pattern::<UIExpandCollapsePattern>()
                .map_err(|_| "此下拉框不支持 UI Automation ExpandCollapse 操作。".to_string())?;
            let before = pattern.get_state()
                .map_err(|_| "无法读取下拉框原始状态，已取消操作。".to_string())?;
            if before == ExpandCollapseState::Expanded {
                return Ok(format!("“{query}”下拉框已经展开，无需重复操作。"));
            }
            pattern.expand().map_err(|_| "下拉框展开操作未能执行。".to_string())?;
            for _ in 0..6 {
                thread::sleep(Duration::from_millis(50));
                if let Ok(after) = pattern.get_state() {
                    if after == ExpandCollapseState::Expanded {
                        return Ok(format!("已展开“{query}”下拉框，并确认当前状态为 Expanded。"));
                    }
                }
            }
            Err("下拉框展开已调用，但未确认其进入展开状态。".into())
        }
        "button" | "menuitem" => {
            target.get_pattern::<UIInvokePattern>()
                .and_then(|pattern| pattern.invoke())
                .map_err(|_| format!("“{query}”不支持所需的 {expected_type} 调用，或操作未能执行。没有改用坐标点击。"))?;
            Ok(format!("已向“{query}”发送 {expected_type} 调用。Windows 未提供通用的业务结果验证，因此不能据此断言页面提交、保存或发送已经成功。"))
        }
        "hyperlink" => {
            let process_name = crate::window_inspection::foreground_process_name()
                .unwrap_or_default();
            if !is_supported_browser_process(&process_name) {
                return Err("网页链接操作仅允许在受支持的浏览器前台执行；本次没有点击链接。".into());
            }
            let before_title = crate::window_inspection::foreground_window_title()
                .ok_or_else(|| "无法读取浏览器当前页面标题；本次没有点击链接。".to_string())?;
            target.get_pattern::<UIInvokePattern>()
                .and_then(|pattern| pattern.invoke())
                .map_err(|_| format!("无法调用网页链接“{query}”。没有改用坐标点击。"))?;

            // A changed top-level title is a useful navigation signal, but not
            // every SPA or same-title destination exposes one. Never claim success
            // when the browser provides no observable transition.
            for _ in 0..20 {
                thread::sleep(Duration::from_millis(100));
                if crate::window_inspection::foreground_process_id() != Some(process_id)
                    || !is_supported_browser_process(
                        &crate::window_inspection::foreground_process_name().unwrap_or_default()
                    )
                {
                    return Err("链接调用后浏览器不再是活动窗口，无法验证导航结果。".into());
                }
                if crate::window_inspection::foreground_window_title()
                    .is_some_and(|title| title != before_title)
                {
                    return Ok(format!("已调用网页链接“{query}”，并检测到浏览器页面标题发生变化。"));
                }
            }
            Err(format!("已向网页链接“{query}”发送调用，但页面标题没有变化；可能是单页应用、同标题页面或链接未生效。VoicePilot 无法确认导航结果，请检查浏览器。"))
        }
        _ => Err("暂不支持这种控件操作。".into()),
    }
}

#[cfg(target_os = "windows")]
pub fn click_named_control(process_id: u32, query: String, expected_type: String) -> Result<String, String> {
    if process_id == 0 { return Err("无法确认当前活动应用的进程。".into()); }
    let query = normalize_control_query(&query)?;
    if !matches!(expected_type.as_str(), "button" | "edit" | "combobox" | "checkbox" | "menuitem" | "hyperlink") {
        return Err("暂不支持这种控件类型。".into());
    }
    std::thread::spawn(move || click_named_control_on_com_thread(process_id, query, expected_type))
        .join().map_err(|_| "Windows UI Automation worker thread stopped unexpectedly.".to_string())?
}

#[cfg(not(target_os = "windows"))]
pub fn click_named_control(_process_id: u32, _query: String, _expected_type: String) -> Result<String, String> {
    Err("控件操作仅支持 Windows 桌面版。".into())
}

#[cfg(target_os = "windows")]
pub fn click_named_button(process_id: u32, query: String) -> Result<String, String> {
    click_named_control(process_id, query, "button".into())
}

#[cfg(not(target_os = "windows"))]
pub fn click_named_button(process_id: u32, query: String) -> Result<String, String> {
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

fn visible_enabled_hyperlinks(controls: impl IntoIterator<Item = ControlSummary>) -> Vec<ControlSummary> {
    controls.into_iter()
        .filter(|control| {
            control_type_matches("hyperlink", &control.control_type)
                && control.is_enabled
                && !control.is_offscreen
                && !control.name.is_empty()
        })
        .take(20)
        .collect()
}

#[cfg(target_os = "windows")]
fn find_named_hyperlinks_on_com_thread(process_id: u32, query: String) -> Result<Vec<ControlSummary>, String> {
    use uiautomation::UIAutomation;

    let automation = UIAutomation::new()
        .map_err(|_| "Windows UI Automation could not be initialized.".to_string())?;
    let elements = automation.create_matcher()
        .process_id(process_id)
        .depth(8)
        .timeout(0)
        .contains_name(query)
        .find_all()
        .map_err(|_| "没有找到符合名称的网页链接。".to_string())?;

    // Filter before applying the result cap: pages often expose many buttons and
    // text controls before their links in the UIA tree.
    let summaries = elements.into_iter().map(|element| summarize_element(&element));
    Ok(visible_enabled_hyperlinks(summaries))
}

/// Return only visible, enabled hyperlink controls matching the supplied name.
#[cfg(target_os = "windows")]
pub fn find_named_hyperlinks(process_id: u32, query: String) -> Result<Vec<ControlSummary>, String> {
    if process_id == 0 {
        return Err("无法确认当前活动应用的进程。".into());
    }
    let query = normalize_control_query(&query)?;
    std::thread::spawn(move || find_named_hyperlinks_on_com_thread(process_id, query))
        .join()
        .map_err(|_| "Windows UI Automation worker thread stopped unexpectedly.".to_string())?
}

#[cfg(not(target_os = "windows"))]
pub fn find_named_hyperlinks(_process_id: u32, _query: String) -> Result<Vec<ControlSummary>, String> {
    Err("网页链接查找仅支持 Windows 桌面版。".into())
}

#[cfg(test)]
mod tests {
    use super::{control_type_matches, limit_text};

    fn sample_control(name: &str, control_type: &str, enabled: bool, offscreen: bool) -> super::ControlSummary {
        super::ControlSummary {
            name: name.into(),
            control_type: control_type.into(),
            automation_id: String::new(),
            class_name: String::new(),
            process_id: 42,
            is_enabled: enabled,
            is_offscreen: offscreen,
            has_keyboard_focus: false,
            is_password: false,
        }
    }

    #[test]
    fn hyperlink_search_filters_before_limiting_results() {
        let mut controls = vec![sample_control("Search", "Edit", true, false); 25];
        controls.extend((0..25).map(|index| sample_control(&format!("Link {index}"), "Hyperlink", true, false)));
        let matches = super::visible_enabled_hyperlinks(controls);
        assert_eq!(matches.len(), 20);
        assert_eq!(matches[0].name, "Link 0");
        assert_eq!(matches[19].name, "Link 19");
    }

    #[test]
    fn hyperlink_search_excludes_hidden_disabled_and_unnamed_controls() {
        let controls = vec![
            sample_control("Visible", "Hyperlink", true, false),
            sample_control("Disabled", "Hyperlink", false, false),
            sample_control("Offscreen", "Hyperlink", true, true),
            sample_control("", "Hyperlink", true, false),
            sample_control("Not a link", "Button", true, false),
        ];
        let matches = super::visible_enabled_hyperlinks(controls);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].name, "Visible");
    }

    #[test]
    fn hyperlink_actions_are_limited_to_known_browser_processes() {
        assert!(super::is_supported_browser_process("chrome.exe"));
        assert!(super::is_supported_browser_process("MSEDGE.EXE"));
        assert!(super::is_supported_browser_process("firefox.exe"));
        assert!(!super::is_supported_browser_process("wechat.exe"));
        assert!(!super::is_supported_browser_process("excel.exe"));
    }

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
    fn excel_cell_readback_requires_an_exact_match() {
        assert_eq!(super::excel_readback_matches("hello", "hello"), true);
        assert_eq!(super::excel_readback_matches("hello", "Hello"), false);
        assert_eq!(super::excel_readback_matches("hello", "hello "), false);
    }

    #[test]
    fn focused_control_text_is_bounded_without_splitting_unicode() {
        assert_eq!(limit_text("你好世界".into(), 2), "你好");
        assert_eq!(limit_text("button".into(), 20), "button");
    }
}
