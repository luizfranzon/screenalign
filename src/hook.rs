//! O hook do mouse, numa thread própria pra nada da interface atrasar o cursor.

use crate::crossing::Setup;
use std::{ptr, sync::RwLock};
use windows_sys::Win32::{
    Foundation::{LPARAM, LRESULT, POINT, RECT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::*,
};

/// `Some` enquanto a correção está ativa.
static SETUP: RwLock<Option<Setup>> = RwLock::new(None);

pub fn set(setup: Option<Setup>) {
    *SETUP.write().unwrap() = setup;
}

pub fn spawn() -> Result<(), ()> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || unsafe {
        let h = SetWindowsHookExW(WH_MOUSE_LL, Some(hook), GetModuleHandleW(ptr::null()), 0);
        let _ = tx.send(!h.is_null());
        if h.is_null() {
            return;
        }
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {}
        UnhookWindowsHookEx(h);
    });
    match rx.recv() {
        Ok(true) => Ok(()),
        _ => Err(()),
    }
}

/// Um jogo (ou outro app) pode prender o cursor num monitor. Aí não atravessamos.
unsafe fn cursor_is_confined(s: &Setup) -> bool {
    let mut clip: RECT = std::mem::zeroed();
    GetClipCursor(&mut clip) != 0 && (clip.left >= s.right.left || clip.right <= s.left.right)
}

unsafe extern "system" fn hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && wparam as u32 == WM_MOUSEMOVE {
        if let Some(s) = SETUP.try_read().ok().and_then(|g| *g) {
            let to = (*(lparam as *const MSLLHOOKSTRUCT)).pt;
            let mut from = POINT { x: 0, y: 0 };
            if GetCursorPos(&mut from) != 0 {
                if let Some((x, y)) = s.cross((from.x, from.y), (to.x, to.y)) {
                    if !cursor_is_confined(&s) {
                        SetCursorPos(x, y);
                        return 1;
                    }
                }
            }
        }
    }
    CallNextHookEx(ptr::null_mut(), code, wparam, lparam)
}
