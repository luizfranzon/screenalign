//! "Iniciar com o Windows", pela chave Run do usuário atual.

use crate::wide;
use std::ptr;
use windows_sys::Win32::System::Registry::*;

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE: &str = "ScreenAlign";

pub fn is_enabled() -> bool {
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(KEY).as_ptr(),
            wide(VALUE).as_ptr(),
            RRF_RT_REG_SZ,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
        ) == 0
    }
}

pub fn set(enabled: bool) -> Result<(), u32> {
    let code = unsafe {
        if enabled {
            let exe = std::env::current_exe().map_err(|_| 0u32)?;
            let command = wide(&format!("\"{}\"", exe.display()));
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                wide(KEY).as_ptr(),
                wide(VALUE).as_ptr(),
                REG_SZ,
                command.as_ptr() as _,
                (command.len() * 2) as u32,
            )
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(KEY).as_ptr(), wide(VALUE).as_ptr())
        }
    };
    if code == 0 { Ok(()) } else { Err(code) }
}
