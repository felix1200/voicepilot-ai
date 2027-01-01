use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowSummary {
    pub title: String,
    pub process_id: u32,
    pub process_name: String,
    pub is_foreground: bool,
}

fn process_name_from_path(path: &str) -> String {
    path.rsplit(|character| character == '\\' || character == '/')
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or("Unknown")
        .to_string()
}

/// Executable selectors must match the process name exactly; ordinary selectors
/// may match a visible window title. This avoids treating "edge" as a match for
/// unrelated titles or similarly named executables.
fn window_matches_query(title: &str, process: &str, query: &str) -> bool {
    let query = query.trim();
    if query.is_empty() {
        return false;
    }
    if query.to_ascii_lowercase().ends_with(".exe") {
        process.eq_ignore_ascii_case(query)
    } else {
        title.to_lowercase().contains(&query.to_lowercase())
            || process.eq_ignore_ascii_case(query)
    }
}

#[cfg(target_os = "windows")]
fn process_name(process_id: u32) -> String {
    use winapi::shared::minwindef::DWORD;
    use winapi::um::handleapi::CloseHandle;
    use winapi::um::processthreadsapi::OpenProcess;
    use winapi::um::winbase::QueryFullProcessImageNameW;
    use winapi::um::winnt::PROCESS_QUERY_LIMITED_INFORMATION;

    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process_id);
        if handle.is_null() {
            return "Unknown".into();
        }
        let mut buffer = vec![0u16; 32768];
        let mut length: DWORD = buffer.len() as DWORD;
        let success = QueryFullProcessImageNameW(handle, 0, buffer.as_mut_ptr(), &mut length);
        let _ = CloseHandle(handle);
        if success == 0 || length == 0 {
            return "Unknown".into();
        }
        let path = String::from_utf16_lossy(&buffer[..length as usize]);
        let name = process_name_from_path(&path);
        if name.is_empty() { "Unknown".into() } else { name }
    }
}

#[cfg(target_os = "windows")]
pub fn process_name_for_id(process_id: u32) -> String {
    if process_id == 0 { "Unknown".into() } else { process_name(process_id) }
}

#[cfg(not(target_os = "windows"))]
pub fn process_name_for_id(_process_id: u32) -> String {
    "Unknown".into()
}

#[cfg(target_os = "windows")]
pub fn list_visible_windows() -> Vec<WindowSummary> {
    use winapi::shared::minwindef::{BOOL, LPARAM};
    use winapi::shared::windef::HWND;
    use winapi::um::winuser::{
        EnumWindows, GetForegroundWindow, GetWindowTextLengthW, GetWindowTextW,
        GetWindowThreadProcessId, IsWindowVisible,
    };

    struct Collector {
        foreground: HWND,
        windows: Vec<WindowSummary>,
    }

    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
        let collector = &mut *(data as *mut Collector);
        if IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        let length = GetWindowTextLengthW(hwnd);
        if length <= 0 {
            return 1;
        }
        let mut buffer = vec![0u16; length as usize + 1];
        let copied = GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32);
        if copied <= 0 {
            return 1;
        }
        let title = String::from_utf16_lossy(&buffer[..copied as usize]).trim().to_string();
        if title.is_empty() {
            return 1;
        }
        let mut process_id = 0u32;
        GetWindowThreadProcessId(hwnd, &mut process_id);
        collector.windows.push(WindowSummary {
            title,
            process_id,
            process_name: process_name(process_id),
            is_foreground: hwnd == collector.foreground,
        });
        1
    }

    let mut collector = Collector {
        foreground: unsafe { GetForegroundWindow() },
        windows: Vec::new(),
    };
    unsafe {
        EnumWindows(Some(collect), &mut collector as *mut Collector as LPARAM);
    }
    collector.windows.sort_by(|a, b| {
        b.is_foreground.cmp(&a.is_foreground).then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
    collector.windows
}

#[cfg(not(target_os = "windows"))]
pub fn list_visible_windows() -> Vec<WindowSummary> {
    Vec::new()
}

/// Capture foreground window identity from one enumeration snapshot. Callers
/// should prefer this over separately reading PID and process name, which can
/// otherwise describe two different windows if focus changes between reads.
pub fn foreground_window() -> Option<WindowSummary> {
    list_visible_windows()
        .into_iter()
        .find(|window| window.is_foreground)
}

pub fn foreground_process_name() -> Option<String> {
    foreground_window().map(|window| window.process_name.to_ascii_lowercase())
}

pub fn foreground_process_id() -> Option<u32> {
    foreground_window().map(|window| window.process_id)
}

#[cfg(target_os = "windows")]
pub fn foreground_window_rect() -> Option<(i32, i32, i32, i32)> {
    use winapi::shared::windef::RECT;
    use winapi::um::winuser::{GetForegroundWindow, GetWindowRect};
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() { return None; }
        let mut rect: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut rect) == 0 { return None; }
        if rect.right <= rect.left || rect.bottom <= rect.top { return None; }
        Some((rect.left, rect.top, rect.right, rect.bottom))
    }
}

#[cfg(not(target_os = "windows"))]
pub fn foreground_window_rect() -> Option<(i32, i32, i32, i32)> { None }

pub fn foreground_window_title() -> Option<String> {
    foreground_window().map(|window| window.title)
}

/// Reports the Win32 thread-level keyboard focus target for the foreground window.
/// This is useful when Qt exposes only its top-level window through UI Automation.
#[cfg(target_os = "windows")]
pub fn foreground_gui_focus_diagnostic() -> String {
    use std::mem::zeroed;
    use winapi::shared::windef::HWND;
    use winapi::um::winuser::{
        GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId,
        GetWindowTextW, IsChild, GUITHREADINFO,
    };

    unsafe {
        let foreground = GetForegroundWindow();
        if foreground.is_null() {
            return "Win32 键盘焦点：没有前台窗口".into();
        }
        let thread_id = GetWindowThreadProcessId(foreground, std::ptr::null_mut());
        if thread_id == 0 {
            return "Win32 键盘焦点：无法读取前台窗口线程".into();
        }
        let mut info: GUITHREADINFO = zeroed();
        info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
        if GetGUIThreadInfo(thread_id, &mut info) == 0 || info.hwndFocus.is_null() {
            return "Win32 键盘焦点：Windows 未返回焦点子窗口".into();
        }
        let focus: HWND = info.hwndFocus;
        let mut pid = 0u32;
        GetWindowThreadProcessId(focus, &mut pid);
        let mut class_buf = [0u16; 256];
        let class_len = GetClassNameW(focus, class_buf.as_mut_ptr(), class_buf.len() as i32);
        let class_name = if class_len > 0 {
            String::from_utf16_lossy(&class_buf[..class_len as usize])
        } else { String::new() };
        let mut title_buf = [0u16; 256];
        let title_len = GetWindowTextW(focus, title_buf.as_mut_ptr(), title_buf.len() as i32);
        let title = if title_len > 0 {
            String::from_utf16_lossy(&title_buf[..title_len as usize])
        } else { String::new() };
        let relation = if focus == foreground { "与前台窗口相同" }
            else if IsChild(foreground, focus) != 0 { "前台窗口的子控件" }
            else { "非前台窗口子控件" };
        format!("Win32 键盘焦点：PID={pid}，Class={class_name:?}，Title={title:?}，{relation}")
    }
}

#[cfg(not(target_os = "windows"))]
pub fn foreground_gui_focus_diagnostic() -> String {
    "Win32 键盘焦点诊断仅支持 Windows。".into()
}

#[cfg(target_os = "windows")]
pub fn foreground_gui_focus_matches_process(expected_process_id: u32) -> bool {
    use std::mem::zeroed;
    use winapi::um::winuser::{
        GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId, IsChild, GUITHREADINFO,
    };
    unsafe {
        let foreground = GetForegroundWindow();
        if foreground.is_null() { return false; }
        let thread_id = GetWindowThreadProcessId(foreground, std::ptr::null_mut());
        if thread_id == 0 { return false; }
        let mut info: GUITHREADINFO = zeroed();
        info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
        if GetGUIThreadInfo(thread_id, &mut info) == 0 || info.hwndFocus.is_null() {
            return false;
        }
        let mut focus_pid = 0u32;
        GetWindowThreadProcessId(info.hwndFocus, &mut focus_pid);
        focus_pid == expected_process_id
            && (info.hwndFocus == foreground || IsChild(foreground, info.hwndFocus) != 0)
    }
}

#[cfg(not(target_os = "windows"))]
pub fn foreground_gui_focus_matches_process(_expected_process_id: u32) -> bool {
    false
}

/// Confirm that Windows reports a real text caret in a bounded vertical
/// region of the foreground window. WeChat's Qt UIA provider may expose only
/// its root window, so the caret's position helps distinguish the top search
/// field from the bottom chat composer before typing.
#[cfg(target_os = "windows")]
fn foreground_gui_caret_is_in_window_region(
    expected_process_id: u32,
    min_percent: i32,
    max_percent: i32,
) -> bool {
    use std::mem::zeroed;
    use winapi::shared::windef::POINT;
    use winapi::um::winuser::{
        ClientToScreen, GetForegroundWindow, GetGUIThreadInfo, GetWindowRect,
        GetWindowThreadProcessId, IsChild, GUITHREADINFO,
    };

    unsafe {
        let foreground = GetForegroundWindow();
        if foreground.is_null() { return false; }
        let thread_id = GetWindowThreadProcessId(foreground, std::ptr::null_mut());
        if thread_id == 0 { return false; }
        let mut info: GUITHREADINFO = zeroed();
        info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
        if GetGUIThreadInfo(thread_id, &mut info) == 0
            || info.hwndFocus.is_null() || info.hwndCaret.is_null() {
            return false;
        }
        let belongs_to_foreground = |hwnd| hwnd == foreground || IsChild(foreground, hwnd) != 0;
        let mut focus_pid = 0u32;
        let mut caret_pid = 0u32;
        GetWindowThreadProcessId(info.hwndFocus, &mut focus_pid);
        GetWindowThreadProcessId(info.hwndCaret, &mut caret_pid);
        if focus_pid != expected_process_id || caret_pid != expected_process_id
            || !belongs_to_foreground(info.hwndFocus)
            || !belongs_to_foreground(info.hwndCaret) {
            return false;
        }

        let mut window_rect = zeroed();
        if GetWindowRect(foreground, &mut window_rect) == 0 {
            return false;
        }
        let height = window_rect.bottom - window_rect.top;
        if height <= 0 { return false; }

        let mut caret_point = POINT { x: info.rcCaret.left, y: info.rcCaret.top };
        if ClientToScreen(info.hwndCaret, &mut caret_point) == 0 {
            return false;
        }
        let relative_y = caret_point.y - window_rect.top;
        relative_y * 100 >= height * min_percent
            && relative_y * 100 <= height * max_percent
    }
}

#[cfg(target_os = "windows")]
pub fn foreground_gui_caret_is_in_chat_composer(expected_process_id: u32) -> bool {
    foreground_gui_caret_is_in_window_region(expected_process_id, 55, 100)
}

#[cfg(target_os = "windows")]
pub fn foreground_gui_caret_is_in_search_field(expected_process_id: u32) -> bool {
    foreground_gui_caret_is_in_window_region(expected_process_id, 0, 45)
}

#[cfg(not(target_os = "windows"))]
pub fn foreground_gui_caret_is_in_chat_composer(_expected_process_id: u32) -> bool {
    false
}
#[cfg(target_os = "windows")]
pub fn foreground_mouse_cursor_is_in_chat_composer(expected_process_id: u32) -> bool {
    use winapi::shared::windef::POINT;
    use winapi::um::winuser::{GetCursorPos, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId};
    unsafe {
        let foreground = GetForegroundWindow();
        if foreground.is_null() { return false; }
        let mut pid = 0u32;
        GetWindowThreadProcessId(foreground, &mut pid);
        if pid != expected_process_id { return false; }
        let mut rect = std::mem::zeroed();
        if GetWindowRect(foreground, &mut rect) == 0 { return false; }
        let mut point = POINT { x: 0, y: 0 };
        if GetCursorPos(&mut point) == 0 { return false; }
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;
        if width <= 0 || height <= 0 { return false; }
        let x = point.x - rect.left;
        let y = point.y - rect.top;
        // WeChat's conversation composer occupies the lower-right portion of
        // the main window. Require the user pointer to remain there when Qt
        // does not expose a native caret HWND through GUITHREADINFO.
        x * 100 >= width * 45 && y * 100 >= height * 55
            && x <= width && y <= height
    }
}

#[cfg(not(target_os = "windows"))]
pub fn foreground_mouse_cursor_is_in_chat_composer(_expected_process_id: u32) -> bool {
    false
}


#[cfg(not(target_os = "windows"))]
pub fn foreground_gui_caret_is_in_search_field(_expected_process_id: u32) -> bool {
    false
}

/// Fail closed unless the foreground window title visibly identifies the requested
/// contact. A one-character query is too ambiguous to use as identity evidence.
pub fn window_title_identifies_contact(title: &str, recipient: &str) -> bool {
    let lowered_title = title.to_ascii_lowercase();
    if title.contains("搜索") || lowered_title.contains("search") {
        return false;
    }
    let normalize = |value: &str| -> String {
        value.chars()
            .filter(|character| character.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    let expected = normalize(recipient);
    // Match a complete title segment, not a substring: searching for "张三"
    // must not accept a chat titled "张三丰 - 微信".
    let exact_segment = title
        .split(|character: char| matches!(character, '-' | '—' | '–' | '|' | '·'))
        .map(normalize)
        .any(|segment| segment == expected);
    expected.chars().count() >= 2 && exact_segment
}

#[cfg(test)]
mod tests {
    use super::process_name_from_path;

    #[test]
    fn chat_window_title_must_identify_the_requested_contact() {
        assert!(super::window_title_identifies_contact("张三 - 微信", "张三"));
        assert!(!super::window_title_identifies_contact("张三丰 - 微信", "张三"));
        assert!(super::window_title_identifies_contact("WeChat - Alice", "Alice"));
        assert!(!super::window_title_identifies_contact("微信", "张三"));
        assert!(!super::window_title_identifies_contact("微信 - 搜索张三", "张三"));
        assert!(!super::window_title_identifies_contact("WeChat Search - Zhang San", "Zhang San"));
        assert!(!super::window_title_identifies_contact("李四 - 微信", "张三"));
        assert!(!super::window_title_identifies_contact("王 - 微信", "王"));
    }

    #[test]
    fn executable_window_selectors_match_only_exact_process_names() {
        assert!(super::window_matches_query("微信", "WeChat.exe", "WeChat.exe"));
        assert!(!super::window_matches_query("Microsoft Edge", "msedge.exe", "edge.exe"));
        assert!(!super::window_matches_query("Edge profile", "chrome.exe", "edge.exe"));
        assert!(super::window_matches_query("Microsoft Edge", "msedge.exe", "Microsoft Edge"));
        assert!(!super::window_matches_query("Microsoft Edge", "msedge.exe", ""));
    }

    #[test]
    fn extracts_process_name_from_windows_and_unix_paths() {
        assert_eq!(process_name_from_path(r"C:\Program Files\Browser\chrome.exe"), "chrome.exe");
        assert_eq!(process_name_from_path("/usr/bin/firefox"), "firefox");
        assert_eq!(process_name_from_path("notepad.exe"), "notepad.exe");
    }
}


/// Changes the state of the current foreground window, or a uniquely matched visible window.
#[cfg(target_os = "windows")]
pub fn manage_window(action: &str, target: Option<&str>) -> Result<String, String> {
    use winapi::shared::minwindef::{BOOL, LPARAM};
    use winapi::shared::windef::HWND;
    use winapi::um::winuser::{
        EnumWindows, GetForegroundWindow, GetWindowTextLengthW, GetWindowTextW,
        GetWindowThreadProcessId, IsWindowVisible, SetForegroundWindow, ShowWindow,
        IsIconic, IsZoomed, IsWindow, PostMessageW, WM_CLOSE,
        SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE,
    };

    let command = match action {
        "maximize" => Some(SW_MAXIMIZE),
        "minimize" => Some(SW_MINIMIZE),
        "restore" | "activate" => Some(SW_RESTORE),
        "close" => None,
        _ => return Err("不支持的窗口操作。".into()),
    };

    struct MatchCollector {
        query: String,
        matches: Vec<(HWND, String, String)>,
    }

    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
        let collector = &mut *(data as *mut MatchCollector);
        if IsWindowVisible(hwnd) == 0 { return 1; }
        let length = GetWindowTextLengthW(hwnd);
        if length <= 0 { return 1; }
        let mut buffer = vec![0u16; length as usize + 1];
        let copied = GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32);
        if copied <= 0 { return 1; }
        let title = String::from_utf16_lossy(&buffer[..copied as usize]).trim().to_string();
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let process = process_name(pid);
        if window_matches_query(&title, &process, &collector.query) {
            collector.matches.push((hwnd, title, process));
        }
        1
    }

    let hwnd = if let Some(name) = target.map(str::trim).filter(|value| !value.is_empty()) {
        let mut collector = MatchCollector { query: name.to_lowercase(), matches: Vec::new() };
        unsafe { EnumWindows(Some(collect), &mut collector as *mut MatchCollector as LPARAM); }
        match collector.matches.len() {
            0 => return Err(format!("没有找到名称包含“{name}”的已打开窗口。")),
            1 => collector.matches[0].0,
            _ => return Err(format!("找到多个与“{name}”相关的窗口。请说出更完整的窗口名称。")),
        }
    } else {
        unsafe { GetForegroundWindow() }
    };

    if hwnd.is_null() {
        return Err("无法识别要操作的窗口。".into());
    }
    if action == "close" {
        unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0); }
        std::thread::sleep(std::time::Duration::from_millis(350));
        let closed = unsafe { IsWindow(hwnd) == 0 };
        return if closed {
            Ok("已关闭目标窗口。".into())
        } else {
            Ok("已向目标窗口发送关闭请求；窗口仍然存在，可能正在等待保存确认或其他提示，请检查屏幕。".into())
        };
    }

    unsafe {
        let _ = SetForegroundWindow(hwnd);
        ShowWindow(hwnd, command.expect("non-close actions have a window command"));
    }
    std::thread::sleep(std::time::Duration::from_millis(180));
    let verified = unsafe {
        match action {
            "maximize" => IsZoomed(hwnd) != 0,
            "minimize" => IsIconic(hwnd) != 0,
            "restore" => IsIconic(hwnd) == 0,
            "activate" => GetForegroundWindow() == hwnd,
            _ => false,
        }
    };
    if !verified {
        return Err("Windows 已收到窗口操作请求，但无法确认窗口状态已改变。".into());
    }
    let label = match action { "maximize" => "最大化", "minimize" => "最小化", "activate" => "切换到前台", _ => "还原" };
    Ok(format!("已将窗口{label}。"))
}

#[cfg(not(target_os = "windows"))]
pub fn manage_window(_action: &str, _target: Option<&str>) -> Result<String, String> {
    Err("窗口管理仅支持 Windows 桌面版。".into())
}
