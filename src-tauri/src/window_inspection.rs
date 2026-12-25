use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowSummary {
    pub title: String,
    pub process_id: u32,
    pub is_foreground: bool,
}

#[cfg(target_os = "windows")]
pub fn list_visible_windows() -> Vec<WindowSummary> {
    use std::ptr;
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
