//! Tem algum monitor cuja janela da frente está em tela cheia?

use crate::crossing::Monitor;
use windows_sys::Win32::{
    Foundation::{BOOL, FALSE, HWND, LPARAM, RECT, TRUE},
    Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED},
    UI::{
        Shell::{SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN},
        WindowsAndMessaging::*,
    },
};

struct Scan<'a> {
    monitors: &'a [Monitor],
    /// Por monitor: `None` até achar a janela da frente, depois se ela está em tela cheia.
    front: Vec<Option<bool>>,
}

pub fn any(monitors: &[Monitor]) -> bool {
    let mut state = 0;
    if unsafe { SHQueryUserNotificationState(&mut state) } >= 0
        && state == QUNS_RUNNING_D3D_FULL_SCREEN
    {
        return true;
    }
    let mut scan = Scan { monitors, front: vec![None; monitors.len()] };
    // EnumWindows percorre de cima pra baixo na ordem Z.
    unsafe { EnumWindows(Some(visit), &mut scan as *mut _ as LPARAM) };
    scan.front.contains(&Some(true))
}

unsafe fn is_app_window(hwnd: HWND) -> bool {
    if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
        return false;
    }
    // Overlays (NVIDIA, Game Bar etc.) cobrem o monitor sem serem um app em tela cheia.
    let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    if ex & (WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) != 0 {
        return false;
    }
    let mut cloaked = 0u32;
    DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, &mut cloaked as *mut _ as _, 4);
    if cloaked != 0 {
        return false;
    }
    let mut class = [0u16; 64];
    let n = GetClassNameW(hwnd, class.as_mut_ptr(), 64).max(0) as usize;
    let class = String::from_utf16_lossy(&class[..n]);
    !matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}

unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> BOOL {
    let scan = &mut *(data as *mut Scan);
    if !is_app_window(hwnd) {
        return TRUE;
    }
    let mut r: RECT = std::mem::zeroed();
    if GetWindowRect(hwnd, &mut r) == 0 {
        return TRUE;
    }
    let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
    let has_title_bar = style & WS_CAPTION == WS_CAPTION;
    for (m, front) in scan.monitors.iter().zip(scan.front.iter_mut()) {
        if front.is_some() {
            continue;
        }
        let w = (r.right.min(m.right) - r.left.max(m.left)).max(0) as i64;
        let h = (r.bottom.min(m.bottom) - r.top.max(m.top)).max(0) as i64;
        let area = (m.right - m.left) as i64 * (m.bottom - m.top) as i64;
        // Janelas pequenas por cima (PiP, popups) não decidem nada.
        if w * h * 2 < area {
            continue;
        }
        let covers = r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom;
        *front = Some(covers && !has_title_bar);
    }
    if scan.front.iter().all(Option::is_some) { FALSE } else { TRUE }
}
