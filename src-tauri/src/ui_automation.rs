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
pub fn is_same_control_identity(left: &ControlSummary, right: &ControlSummary) -> bool {
    left.process_id == right.process_id
        && left.name == right.name
        && left.control_type == right.control_type
        && left.automation_id == right.automation_id
        && left.class_name == right.class_name
}

pub fn is_wechat_search_control_summary(summary: &ControlSummary) -> bool {
    let identity = format!(
        "{} {} {}",
        summary.name, summary.automation_id, summary.class_name
    ).to_ascii_lowercase();
    // A generic Edit control may be the chat composer. Require an accessible
    // search identity so a failed Ctrl+F can never redirect the query into chat.
    let kind = summary.control_type.to_ascii_lowercase();
    let editable = kind.contains("edit") || kind.contains("编辑")
        || kind.contains("文本框") || kind.contains("custom") || kind.contains("自定义");
    editable && (identity.contains("search") || identity.contains("搜索"))
}

pub fn is_wechat_chat_composer_control_summary(summary: &ControlSummary) -> bool {
    let identity = format!(
        "{} {} {}",
        summary.name, summary.automation_id, summary.class_name
    ).to_ascii_lowercase();
    let kind = summary.control_type.to_ascii_lowercase();
    let editable = kind.contains("edit") || kind.contains("编辑")
        || kind.contains("document") || kind.contains("文档")
        || kind.contains("custom") || kind.contains("自定义");
    let chat_identity = ["message", "消息", "chat", "聊天", "composer", "compose", "input", "输入"]
        .iter().any(|marker| identity.contains(marker));
    editable && chat_identity && !is_wechat_search_control_summary(summary)
}

/// Some WeChat Qt builds expose the top-level Qt window, not the focused
/// search child, through UI Automation. This is accepted only as a *search
/// context* after this command has explicitly sent Ctrl+F while WeChat is
/// foregrounded; it is never treated as a generally editable control.
pub fn is_wechat_qt_root_window(summary: &ControlSummary) -> bool {
    summary.name == "微信"
        && summary.control_type.to_ascii_lowercase().contains("窗口")
        && summary.class_name == "Qt51514QWindowIcon"
        && summary.process_id > 0
}

pub fn is_wechat_qt_search_context(summary: &ControlSummary) -> bool {
    is_wechat_qt_root_window(summary)
        && summary.is_enabled
        && !summary.is_offscreen
        && summary.has_keyboard_focus
        && !summary.is_password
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
    fn control_identity_requires_the_same_process_and_accessible_identity() {
        let original = control("搜索", "Edit", "search-input");
        let same = control("搜索", "Edit", "search-input");
        let other_field = control("输入消息", "Edit", "chat-input");
        assert!(super::is_same_control_identity(&original, &same));
        assert!(!super::is_same_control_identity(&original, &other_field));
    }

    #[test]
    fn recognizes_only_the_known_wechat_qt_root_as_a_search_context() {
        let mut root = control("微信", "窗口", "");
        root.class_name = "Qt51514QWindowIcon".into();
        assert!(super::is_wechat_qt_search_context(&root));
        assert!(!super::is_wechat_search_control_summary(&root));
        root.has_keyboard_focus = false;
        assert!(!super::is_wechat_qt_search_context(&root));
        root.has_keyboard_focus = true;
        root.class_name = "OtherWindow".into();
        assert!(!super::is_wechat_qt_search_context(&root));
    }

    #[test]
    fn accepts_standard_edit_search_fields() {
        assert!(is_wechat_search_control_summary(&control("搜索", "Edit", "")));
        assert!(!is_wechat_search_control_summary(&control("输入消息", "Edit", "")));
        assert!(!is_wechat_search_control_summary(&control("", "Edit", "")));
    }

    #[test]
    fn chat_composer_requires_an_accessible_chat_or_message_identity() {
        assert!(super::is_wechat_chat_composer_control_summary(&control("输入消息", "Edit", "")));
        assert!(super::is_wechat_chat_composer_control_summary(&control("", "Edit", "chat-input")));
        assert!(!super::is_wechat_chat_composer_control_summary(&control("搜索", "Edit", "search-input")));
        assert!(!super::is_wechat_chat_composer_control_summary(&control("", "Edit", "")));
    }

    #[test]
    fn accepts_custom_controls_only_with_explicit_search_identity() {
        assert!(is_wechat_search_control_summary(&control("Search", "Custom", "")));
        assert!(is_wechat_search_control_summary(&control("", "Custom", "搜索输入框")));
        assert!(!is_wechat_search_control_summary(&control("工具栏", "Custom", "")));
        assert!(!is_wechat_search_control_summary(&control("Search", "Button", "")));
        assert!(!is_wechat_search_control_summary(&control("搜索", "Hyperlink", "")));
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
fn find_wechat_search_element_on_com_thread(
    automation: &uiautomation::UIAutomation,
    expected_process_id: u32,
    expected_control: Option<&ControlSummary>,
) -> Result<uiautomation::UIElement, String> {
    let elements = automation.create_matcher()
        .process_id(expected_process_id)
        .depth(9)
        .timeout(1200)
        .find_all()
        .map_err(|_| "无法枚举微信窗口中的可访问控件。".to_string())?;
    let mut candidates = elements.into_iter().filter(|element| {
        let summary = summarize_element(element);
        summary.process_id == expected_process_id
            && summary.is_enabled && !summary.is_offscreen && !summary.is_password
            && is_wechat_search_control_summary(&summary)
            && expected_control.map_or(true, |expected| is_same_control_identity(&summary, expected))
    });
    let target = candidates.next().ok_or_else(|| {
        "微信窗口中没有找到可唯一确认的搜索输入控件（名称或 AutomationId 必须明确包含“搜索”或“search”）。".to_string()
    })?;
    if candidates.next().is_some() {
        return Err("微信窗口中发现多个符合条件的搜索输入控件，无法安全决定输入目标。".into());
    }
    Ok(target)
}

#[cfg(target_os = "windows")]
pub fn focus_wechat_search_control(expected_process_id: u32) -> Result<ControlSummary, String> {
    use std::{thread, time::Duration};
    use uiautomation::UIAutomation;
    if crate::window_inspection::foreground_process_id() != Some(expected_process_id) {
        return Err("微信已不在前台，未尝试聚焦搜索框。".into());
    }
    let automation = UIAutomation::new()
        .map_err(|_| "Windows UI Automation could not be initialized.".to_string())?;
    let target = find_wechat_search_element_on_com_thread(&automation, expected_process_id, None)?;
    target.set_focus().map_err(|_| "已找到微信搜索控件，但 Windows 未能将键盘焦点转移到该控件。".to_string())?;
    thread::sleep(Duration::from_millis(120));
    let summary = summarize_element(&target);
    if !target.has_keyboard_focus().unwrap_or(false)
        || !summary.is_enabled || summary.is_offscreen || summary.is_password
        || !is_wechat_search_control_summary(&summary)
        || crate::window_inspection::foreground_process_id() != Some(expected_process_id) {
        return Err(format!(
            "已请求聚焦微信搜索控件，但焦点核验未通过：名称“{}”，类型“{}”，AutomationId“{}”，Class“{}”，键盘焦点={}。",
            summary.name, summary.control_type, summary.automation_id, summary.class_name,
            target.has_keyboard_focus().unwrap_or(false)
        ));
    }
    Ok(summary)
}

#[cfg(not(target_os = "windows"))]
pub fn focus_wechat_search_control(_expected_process_id: u32) -> Result<ControlSummary, String> {
    Err("微信搜索控件聚焦仅支持 Windows 桌面版。".into())
}

#[cfg(target_os = "windows")]
pub fn verify_wechat_search_control_focus(expected_control: ControlSummary) -> Result<ControlSummary, String> {
    use uiautomation::UIAutomation;
    let automation = UIAutomation::new()
        .map_err(|_| "Windows UI Automation could not be initialized.".to_string())?;
    let element = find_wechat_search_element_on_com_thread(
        &automation, expected_control.process_id, Some(&expected_control)
    )?;
    let summary = summarize_element(&element);
    if !element.has_keyboard_focus().unwrap_or(false)
        || !summary.is_enabled || summary.is_offscreen || summary.is_password
        || crate::window_inspection::foreground_process_id() != Some(expected_control.process_id) {
        return Err("微信搜索框已不再持有键盘焦点；未输入搜索词。".into());
    }
    Ok(summary)
}

#[cfg(not(target_os = "windows"))]
pub fn verify_wechat_search_control_focus(_expected_control: ControlSummary) -> Result<ControlSummary, String> {
    Err("微信搜索框焦点核验仅支持 Windows 桌面版。".into())
}
#[cfg(target_os = "windows")]
fn verify_focused_edit_value_on_com_thread(expected_control: ControlSummary) -> Result<Option<String>, String> {
    use uiautomation::{patterns::UIValuePattern, UIAutomation};
    let automation = UIAutomation::new()
        .map_err(|_| "Windows UI Automation could not be initialized.".to_string())?;
    let element = find_wechat_search_element_on_com_thread(
        &automation, expected_control.process_id, Some(&expected_control)
    )?;
    let summary = summarize_element(&element);
    if !element.has_keyboard_focus().unwrap_or(false) || !summary.is_enabled
        || summary.is_offscreen || summary.is_password {
        return Err(format!(
            "输入搜索词后焦点核验失败。当前控件：名称“{}”，类型“{}”，AutomationId“{}”，Class“{}”，进程ID={}，可用={}，屏幕内={}，键盘焦点={}，密码框={}。",
            summary.name, summary.control_type, summary.automation_id, summary.class_name,
            summary.process_id, summary.is_enabled, !summary.is_offscreen,
            summary.has_keyboard_focus, summary.is_password
        ));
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
    // Return the observed value even when it differs from the requested text.
    // The caller must be able to retry input and then use the guarded UIA fallback;
    // treating a stale/empty readback as a fatal focus error prevented both.
    // None means this WeChat build does not publish text through UI Automation.
    Ok(value)
}

#[cfg(target_os = "windows")]
fn set_wechat_search_value_on_com_thread(
    expected_control: ControlSummary,
    expected_value: String,
    cancel_epoch: u64,
    local_cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> Result<String, String> {
    use std::sync::atomic::Ordering;
    use uiautomation::{patterns::UIValuePattern, UIAutomation};

    let ensure_active = || {
        if local_cancel.load(Ordering::SeqCst) {
            return Err("微信搜索框备用输入已超时取消；没有继续发起写入。".to_string());
        }
        crate::ensure_voice_command_not_cancelled(cancel_epoch)
    };
    ensure_active()?;
    if expected_value.is_empty() || expected_value.chars().count() > 80 {
        return Err("微信搜索词长度无效；未执行备用输入。".into());
    }
    if crate::window_inspection::foreground_process_id() != Some(expected_control.process_id)
        || !crate::window_inspection::foreground_process_name().as_deref().is_some_and(|name| {
            matches!(name.to_ascii_lowercase().as_str(),
                "wechat.exe" | "weixin.exe" | "wechatappex.exe" | "wechatapp.exe")
        }) {
        return Err("微信已不在前台，未执行备用输入。".into());
    }

    let automation = UIAutomation::new()
        .map_err(|_| "无法初始化 Windows UI Automation 备用输入。".to_string())?;
    let element = find_wechat_search_element_on_com_thread(
        &automation, expected_control.process_id, Some(&expected_control)
    )?;
    let summary = summarize_element(&element);
    // Qt-based WeChat builds may report the top-level window as the focused UIA
    // element. Verify keyboard focus on the exact search descendant instead.
    if !element.has_keyboard_focus().unwrap_or(false)
        || !summary.is_enabled || summary.is_offscreen
        || summary.is_password || !is_wechat_search_control_summary(&summary) {
        return Err("备用输入已取消：当前焦点已不再是此前确认的同一个微信搜索框。".into());
    }

    let pattern = element.get_pattern::<UIValuePattern>()
        .map_err(|_| "当前微信搜索框不支持 UI Automation 文本写入；未更改剪贴板或输入其他控件。".to_string())?;
    if pattern.is_readonly().unwrap_or(true) {
        return Err("微信搜索框为只读状态，备用输入已取消。".into());
    }
    ensure_active()?;
    pattern.set_value(&expected_value)
        .map_err(|_| "Windows UI Automation 未能写入微信搜索框。".to_string())?;
    ensure_active()?;

    let actual = pattern.get_value()
        .map_err(|_| "备用输入已提交，但无法从微信搜索框读回文字。".to_string())?;
    ensure_active()?;
    if actual != expected_value {
        return Err("微信搜索框备用输入读回内容不一致；未继续操作。".into());
    }
    if crate::window_inspection::foreground_process_id() != Some(expected_control.process_id) {
        return Err("备用输入后微信活动窗口发生变化；后续操作已停止。".into());
    }
    Ok("已通过 Windows UI Automation 备用写入，并精确读回核验。".into())
}

#[cfg(target_os = "windows")]
pub fn set_wechat_search_value(expected_control: ControlSummary, expected_value: String, cancel_epoch: u64) -> Result<String, String> {
    use std::sync::{atomic::{AtomicBool, Ordering}, mpsc, Arc};
    use std::time::Duration;

    let local_cancel = Arc::new(AtomicBool::new(false));
    let worker_cancel = Arc::clone(&local_cancel);
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let _ = tx.send(set_wechat_search_value_on_com_thread(
            expected_control, expected_value, cancel_epoch, worker_cancel,
        ));
    });

    match rx.recv_timeout(Duration::from_secs(2)) {
        Ok(result) => result,
        Err(mpsc::RecvTimeoutError::Timeout) => {
            // The worker checks this flag immediately before the UIA write and
            // after each blocking UIA call, preventing a timed-out queued worker
            // from starting a late write once it resumes.
            local_cancel.store(true, Ordering::SeqCst);
            Err("微信搜索框备用输入超时（2 秒）；已发出取消信号，请检查当前搜索框。".to_string())
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            Err("微信搜索框备用输入线程异常退出；请检查当前搜索框。".to_string())
        }
    }
}

#[cfg(not(target_os = "windows"))]
pub fn set_wechat_search_value(_expected_control: ControlSummary, _expected_value: String, _cancel_epoch: u64) -> Result<String, String> {
    Err("微信搜索框备用输入仅支持 Windows 桌面版。".into())
}

#[cfg(target_os = "windows")]
pub fn verify_focused_edit_value(expected_control: ControlSummary) -> Result<Option<String>, String> {
    use std::{sync::mpsc, time::Duration};
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let _ = tx.send(verify_focused_edit_value_on_com_thread(expected_control));
    });
    rx.recv_timeout(Duration::from_secs(2))
        .map_err(|_| "输入后核对微信搜索框超时（2 秒）。请检查搜索框是否已收到文字。".to_string())?
}

#[cfg(not(target_os = "windows"))]
pub fn verify_focused_edit_value(_expected_control: ControlSummary) -> Result<Option<String>, String> {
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
    use std::{sync::mpsc, time::Duration};
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let _ = tx.send(verify_focused_excel_cell_value_on_com_thread(expected_process_id, expected_value));
    });
    rx.recv_timeout(Duration::from_secs(3))
        .map_err(|_| "核对 Excel 单元格内容超时（3 秒）；已停止后续录入，请检查当前单元格。".to_string())?
}

#[cfg(not(target_os = "windows"))]
pub fn verify_focused_excel_cell_value(_expected_process_id: u32, _expected_value: String) -> Result<String, String> {
    Err("Excel 单元格验证仅支持 Windows 桌面版。".into())
}



#[cfg(target_os = "windows")]
fn read_visible_text_on_com_thread(expected_process_id: u32, app_label: &str) -> Result<String, String> {
    use uiautomation::{patterns::UITextPattern, UIAutomation};
    if expected_process_id == 0 || crate::window_inspection::foreground_process_id() != Some(expected_process_id) {
        return Err(format!("{app_label}活动窗口已变化，未读取可见文字。"));
    }
    let automation = UIAutomation::new()
        .map_err(|_| "Windows UI Automation could not be initialized.".to_string())?;
    let elements = automation.create_matcher()
        .process_id(expected_process_id)
        .depth(9)
        .timeout(1500)
        .find_all()
         .map_err(|_| format!("无法读取{app_label}可访问文本。"))?;
    let mut output = String::new();
    let mut seen = std::collections::HashSet::new();
    for element in elements.into_iter().take(80) {
        let summary = summarize_element(&element);
        let kind = summary.control_type.to_ascii_lowercase();
        if summary.process_id != expected_process_id || summary.is_offscreen || summary.is_password
            || kind.contains("edit") || kind.contains("编辑") {
            continue;
        }
        // Some desktop apps expose message bubbles as accessible names without
        // implementing TextPattern. Preserve those bounded text/list-item names.
        let is_message_like = ["text", "document", "listitem", "list item", "dataitem", "custom", "文本", "文档", "列表项"]
            .iter().any(|kind_name| kind.contains(kind_name));
        if is_message_like && !summary.name.trim().is_empty() {
            let normalized = summary.name.split_whitespace().collect::<Vec<_>>().join(" ");
            if !normalized.is_empty() && seen.insert(normalized.clone()) {
                if !output.is_empty() { output.push('\n'); }
                output.push_str(&normalized);
            }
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
        return Err(format!("读取{app_label}文字期间活动窗口发生变化；已丢弃本次结果。"));
    }
    Ok(output)
}

#[cfg(target_os = "windows")]
pub fn read_visible_text_for_process(expected_process_id: u32, app_label: &str) -> Result<String, String> {
    use std::{sync::mpsc, time::Duration};
    let app_label = app_label.to_string();
    let timeout_label = app_label.clone();
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let _ = tx.send(read_visible_text_on_com_thread(expected_process_id, &app_label));
    });
    rx.recv_timeout(Duration::from_secs(4))
        .map_err(|_| format!("读取{timeout_label}可见文字超时（4 秒）；未执行其他聊天操作。"))?
}

#[cfg(not(target_os = "windows"))]
pub fn read_visible_text_for_process(_expected_process_id: u32, _app_label: &str) -> Result<String, String> {
    Err("可见文字读取仅支持 Windows 桌面版。".into())
}

#[cfg(target_os = "windows")]
pub fn read_visible_text(expected_process_id: u32) -> Result<String, String> {
    read_visible_text_for_process(expected_process_id, "浏览器")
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
fn open_unique_wechat_contact_result_on_com_thread(process_id: u32, query: String) -> Result<String, String> {
    use uiautomation::{patterns::UIInvokePattern, UIAutomation};
    if crate::window_inspection::foreground_process_id() != Some(process_id) {
        return Err("微信活动窗口已变化，未打开搜索结果。".into());
    }
    let automation = UIAutomation::new()
        .map_err(|_| "Windows UI Automation could not be initialized.".to_string())?;
    let elements = automation.create_matcher()
        .process_id(process_id)
        .depth(8)
        .timeout(0)
        .name(query.clone())
        .find_all()
        .map_err(|_| "微信没有通过 UI Automation 暴露可访问的联系人搜索结果。".to_string())?;
    let mut candidates = elements.into_iter().filter(|element| {
        let summary = summarize_element(element);
        let kind = summary.control_type.to_ascii_lowercase();
        summary.process_id == process_id
            && summary.name.trim().eq_ignore_ascii_case(&query)
            && summary.is_enabled && !summary.is_offscreen
            && (kind.contains("listitem") || kind.contains("list item")
                || kind.contains("dataitem") || kind.contains("data item")
                || kind.contains("button") || kind.contains("按钮"))
    });
    let target = candidates.next()
        .ok_or_else(|| format!("搜索结果中没有找到名称与“{query}”完全一致、可访问且可操作的联系人条目；没有自动选择其他结果。"))?;
    if candidates.next().is_some() {
        return Err(format!("搜索结果中有多个名称为“{query}”的可操作条目；为避免打开错误联系人，请手动确认。"));
    }
    let summary = summarize_element(&target);
    if summary.process_id != process_id || !summary.is_enabled || summary.is_offscreen
        || crate::window_inspection::foreground_process_id() != Some(process_id) {
        return Err("联系人搜索结果的所属进程或可见状态已变化，未执行打开操作。".into());
    }
    target.get_pattern::<UIInvokePattern>()
        .and_then(|pattern| pattern.invoke())
        .map_err(|_| "已找到唯一联系人条目，但微信未提供可调用的打开操作；未改用盲目坐标点击。".to_string())?;
    Ok(format!("已调用唯一匹配的微信联系人“{query}”搜索结果。"))
}

#[cfg(target_os = "windows")]
pub fn open_unique_wechat_contact_result(process_id: u32, query: String) -> Result<String, String> {
    if process_id == 0 { return Err("无法确认微信活动窗口的进程。".into()); }
    let query = normalize_control_query(&query)?;
    std::thread::spawn(move || open_unique_wechat_contact_result_on_com_thread(process_id, query))
        .join().map_err(|_| "Windows UI Automation worker thread stopped unexpectedly.".to_string())?
}

#[cfg(not(target_os = "windows"))]
pub fn open_unique_wechat_contact_result(_process_id: u32, _query: String) -> Result<String, String> {
    Err("微信联系人搜索结果操作仅支持 Windows 桌面版。".into())
}

#[cfg(target_os = "windows")]
fn focus_unique_wechat_chat_composer_on_com_thread(process_id: u32) -> Result<String, String> {
    use std::{thread, time::Duration};
    use uiautomation::UIAutomation;
    if crate::window_inspection::foreground_process_id() != Some(process_id) {
        return Err("微信活动窗口已变化，未定位聊天输入框。".into());
    }
    let automation = UIAutomation::new()
        .map_err(|_| "Windows UI Automation could not be initialized.".to_string())?;
    let elements = automation.create_matcher()
        .process_id(process_id)
        .depth(8)
        .timeout(0)
        .find_all()
        .map_err(|_| "微信没有通过 UI Automation 暴露聊天输入框。".to_string())?;
    let mut candidates = elements.into_iter().filter(|element| {
        let summary = summarize_element(element);
        summary.process_id == process_id && summary.is_enabled && !summary.is_offscreen
            && is_wechat_chat_composer_control_summary(&summary)
    });
    let target = candidates.next()
        .ok_or_else(|| "联系人已打开，但微信没有通过 UI Automation 暴露可确认的聊天消息输入框。".to_string())?;
    if candidates.next().is_some() {
        return Err("联系人已打开，但检测到多个可能的聊天输入框；为避免焦点错位，没有自动输入。".into());
    }
    let summary = summarize_element(&target);
    if !is_wechat_chat_composer_control_summary(&summary)
        || summary.process_id != process_id || !summary.is_enabled || summary.is_offscreen
        || crate::window_inspection::foreground_process_id() != Some(process_id) {
        return Err("聊天输入框焦点核验未通过，未执行输入。".into());
    }
    target.set_focus().map_err(|_| "无法将键盘焦点定位到微信聊天消息输入框。".to_string())?;
    thread::sleep(Duration::from_millis(100));
    if target.has_keyboard_focus().unwrap_or(false)
        && crate::window_inspection::foreground_process_id() == Some(process_id) {
        Ok("已将键盘焦点定位到微信聊天消息输入框，并确认焦点状态。".into())
    } else {
        Err("已请求定位聊天消息输入框，但 Windows 未确认键盘焦点已转移。".into())
    }
}

#[cfg(target_os = "windows")]
pub fn focus_unique_wechat_chat_composer(process_id: u32) -> Result<String, String> {
    if process_id == 0 { return Err("无法确认微信活动窗口的进程。".into()); }
    std::thread::spawn(move || focus_unique_wechat_chat_composer_on_com_thread(process_id))
        .join().map_err(|_| "Windows UI Automation worker thread stopped unexpectedly.".to_string())?
}

#[cfg(not(target_os = "windows"))]
pub fn focus_unique_wechat_chat_composer(_process_id: u32) -> Result<String, String> {
    Err("微信聊天输入框聚焦仅支持 Windows 桌面版。".into())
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
