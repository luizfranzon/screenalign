//! ScreenAlign: ícone na bandeja que mantém a travessia entre dois monitores na altura física certa.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;
mod calibrate;
mod config;
mod crossing;
mod fullscreen;
mod hook;
mod monitors;
mod status;

use crossing::Setup;
use status::Status;
use std::{cell::RefCell, ptr};
use windows_sys::Win32::{
    Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, WPARAM},
    Graphics::Gdi::{CreateBitmap, DeleteObject},
    System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
    UI::{
        HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2},
        Input::KeyboardAndMouse::{
            RegisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
        },
        Shell::*,
        WindowsAndMessaging::*,
    },
};

const WM_TRAY: u32 = WM_APP + 1;
const CMD_CALIBRATE: usize = 101;
const CMD_TOGGLE: usize = 102;
const CMD_AUTOSTART: usize = 103;
const CMD_QUIT: usize = 104;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

struct App {
    enabled: bool,
    saved: Option<Setup>,
    status: Status,
    icons: [HICON; 2],
    taskbar_created: u32,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

// O RefCell nunca fica emprestado durante uma chamada ao Windows, que pode reentrar na wndproc.
fn with<T>(f: impl FnOnce(&mut App) -> T) -> T {
    APP.with(|a| f(a.borrow_mut().as_mut().unwrap()))
}

fn message(text: &str) {
    unsafe {
        MessageBoxW(
            ptr::null_mut(),
            wide(text).as_ptr(),
            wide("ScreenAlign").as_ptr(),
            MB_OK | MB_ICONINFORMATION | MB_SETFOREGROUND,
        );
    }
}

/// Dois retângulos (os monitores) e uma linha que atravessa os dois.
fn make_icon(rgb: u32) -> HICON {
    let mut pixels = [0u32; 32 * 32];
    let mut fill = |x0: usize, x1: usize, y0: usize, y1: usize, color: u32| {
        for y in y0..y1 {
            pixels[y * 32 + x0..y * 32 + x1].fill(color);
        }
    };
    fill(1, 15, 5, 27, 0xFF000000 | rgb);
    fill(17, 31, 9, 25, 0xFF000000 | rgb);
    fill(3, 13, 7, 25, 0xFF1E1E1E);
    fill(19, 29, 11, 23, 0xFF1E1E1E);
    fill(3, 29, 16, 19, 0xFF000000 | rgb);
    unsafe {
        let color = CreateBitmap(32, 32, 1, 32, pixels.as_ptr() as _);
        let mask_bits = [0u8; 32 * 4];
        let mask = CreateBitmap(32, 32, 1, 1, mask_bits.as_ptr() as _);
        let info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let icon = CreateIconIndirect(&info);
        DeleteObject(color);
        DeleteObject(mask);
        icon
    }
}

fn tray(hwnd: HWND, action: NOTIFY_ICON_MESSAGE) {
    let (status, icons) = with(|a| (a.status, a.icons));
    unsafe {
        let mut data: NOTIFYICONDATAW = std::mem::zeroed();
        data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = hwnd;
        data.uID = 1;
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = WM_TRAY;
        data.hIcon = icons[(status != Status::Active) as usize];
        let tip = wide(&format!("ScreenAlign: {}", status.label()));
        let n = tip.len().min(data.szTip.len() - 1);
        data.szTip[..n].copy_from_slice(&tip[..n]);
        Shell_NotifyIconW(action, &data);
    }
}

/// Recalcula o estado, liga ou desliga o hook de acordo e atualiza o ícone.
fn refresh(hwnd: HWND) {
    let found = monitors::list();
    let (enabled, saved, previous) = with(|a| (a.enabled, a.saved, a.status));
    let status = Status::of(
        enabled,
        calibrate::is_open(),
        fullscreen::any(&found),
        saved.as_ref(),
        &found,
    );
    hook::set(saved.filter(|_| status == Status::Active));
    if status != previous {
        with(|a| a.status = status);
        tray(hwnd, NIM_MODIFY);
    }
}

fn start_calibration(hwnd: HWND) {
    let found = monitors::list();
    match found[..] {
        [left, right] if left.right == right.left => {
            let saved = with(|a| a.saved);
            calibrate::open(hwnd, left, right, saved.as_ref());
            refresh(hwnd);
        }
        _ => message("O ScreenAlign funciona com exatamente dois monitores, lado a lado."),
    }
}

fn show_menu(hwnd: HWND) {
    let (enabled, status) = with(|a| (a.enabled, a.status));
    let check = |on: bool| if on { MF_CHECKED } else { MF_UNCHECKED };
    unsafe {
        let menu = CreatePopupMenu();
        let item = |flags: u32, id: usize, label: &str| {
            AppendMenuW(menu, flags, id, wide(label).as_ptr());
        };
        item(MF_STRING | MF_GRAYED, 0, status.label());
        AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
        item(MF_STRING, CMD_CALIBRATE, "Calibrar");
        item(MF_STRING | check(enabled), CMD_TOGGLE, "Ativado\tCtrl+Alt+Shift+A");
        item(MF_STRING | check(autostart::is_enabled()), CMD_AUTOSTART, "Iniciar com o Windows");
        AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
        item(MF_STRING, CMD_QUIT, "Sair");

        let mut at = POINT { x: 0, y: 0 };
        GetCursorPos(&mut at);
        // Sem isso o menu não fecha ao clicar fora dele.
        SetForegroundWindow(hwnd);
        TrackPopupMenu(menu, TPM_RIGHTBUTTON, at.x, at.y, 0, hwnd, ptr::null());
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
    }
}

fn command(hwnd: HWND, id: usize) {
    match id {
        CMD_CALIBRATE => start_calibration(hwnd),
        CMD_TOGGLE => {
            with(|a| a.enabled = !a.enabled);
            refresh(hwnd);
        }
        CMD_AUTOSTART => {
            if let Err(code) = autostart::set(!autostart::is_enabled()) {
                message(&format!("Não consegui alterar o início com o Windows (erro {code})."));
            }
        }
        CMD_QUIT => unsafe {
            DestroyWindow(hwnd);
        },
        _ => {}
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TRAY => {
            if matches!(lparam as u32, WM_LBUTTONUP | WM_RBUTTONUP) {
                show_menu(hwnd);
            }
        }
        WM_COMMAND => command(hwnd, wparam & 0xFFFF),
        WM_HOTKEY => command(hwnd, CMD_TOGGLE),
        WM_TIMER | WM_DISPLAYCHANGE => {
            if msg == WM_DISPLAYCHANGE {
                calibrate::cancel();
            }
            refresh(hwnd);
        }
        calibrate::WM_CALIBRATION_DONE => {
            if let Some(setup) = calibrate::take_result() {
                if let Err(e) = config::save(&setup) {
                    message(&format!(
                        "A calibração vale até você fechar o ScreenAlign, mas não consegui salvar:\n{e}"
                    ));
                }
                with(|a| a.saved = Some(setup));
            }
            refresh(hwnd);
        }
        WM_DESTROY => {
            tray(hwnd, NIM_DELETE);
            PostQuitMessage(0);
        }
        _ => {
            // O Explorer reiniciou: o ícone precisa ser recriado.
            if APP.with(|a| a.borrow().as_ref().is_some_and(|a| a.taskbar_created == msg)) {
                tray(hwnd, NIM_ADD);
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
    }
    0
}

fn main() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CreateMutexW(ptr::null(), 0, wide("Local\\ScreenAlign").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            message("O ScreenAlign já está aberto. Procure o ícone na bandeja, perto do relógio.");
            return;
        }
    }
    if hook::spawn().is_err() {
        message("Não consegui acompanhar o mouse (falha ao instalar o hook).");
        return;
    }

    APP.with(|a| {
        *a.borrow_mut() = Some(App {
            enabled: true,
            saved: config::load(),
            status: Status::NotCalibrated,
            icons: [make_icon(0x3DA5F4), make_icon(0x8A8A8A)],
            taskbar_created: unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) },
        })
    });

    unsafe {
        let instance = GetModuleHandleW(ptr::null());
        let class = wide("ScreenAlignMain");
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(wndproc);
        wc.hInstance = instance;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        // Janela de topo invisível (e não message-only) pra receber WM_DISPLAYCHANGE e TaskbarCreated.
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            wide("ScreenAlign").as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            ptr::null(),
        );
        if hwnd.is_null() {
            message("Não consegui iniciar o ScreenAlign.");
            return;
        }
        tray(hwnd, NIM_ADD);
        let modifiers = MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT;
        if RegisterHotKey(hwnd, 1, modifiers, b'A' as u32) == 0 {
            message("O atalho Ctrl+Alt+Shift+A está em uso por outro programa.\nUse o ícone na bandeja para pausar.");
        }
        SetTimer(hwnd, 1, 500, None);
        refresh(hwnd);
        if with(|a| a.saved.is_none()) {
            start_calibration(hwnd);
        }

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
