//! Os monitores conectados, da esquerda pra direita.

use crate::crossing::Monitor;
use std::ptr;
use windows_sys::Win32::{
    Foundation::{BOOL, LPARAM, RECT, TRUE},
    Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO},
};

unsafe extern "system" fn collect(m: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
    let list = &mut *(data as *mut Vec<Monitor>);
    let mut info: MONITORINFO = std::mem::zeroed();
    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(m, &mut info) != 0 {
        let r = info.rcMonitor;
        list.push(Monitor { left: r.left, top: r.top, right: r.right, bottom: r.bottom });
    }
    TRUE
}

pub fn list() -> Vec<Monitor> {
    let mut list: Vec<Monitor> = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            ptr::null_mut(),
            ptr::null(),
            Some(collect),
            &mut list as *mut _ as LPARAM,
        );
    }
    list.sort_by_key(|m| m.left);
    list
}
