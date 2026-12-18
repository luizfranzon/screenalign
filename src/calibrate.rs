//! A tela de calibração: uma janela por monitor, com duas linhas de referência arrastáveis.

use crate::{
    crossing::{Calibration, Monitor, Setup},
    wide,
};
use std::{cell::RefCell, ptr};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

/// Enviada à janela principal quando a calibração termina. O resultado sai por `take_result`.
pub const WM_CALIBRATION_DONE: u32 = WM_APP + 2;

// COLORREF é 0x00BBGGRR.
const COLORS: [u32; 2] = [0x00F0C020, 0x002090FF];
const NAMES: [&str; 2] = ["A", "B"];

#[derive(Clone)]
struct State {
    owner: HWND,
    windows: [HWND; 2],
    monitors: [Monitor; 2],
    /// `lines[monitor][linha]`, em pixels a partir do topo do monitor.
    lines: [[i32; 2]; 2],
    selected: (usize, usize),
    dragging: bool,
    error: bool,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static RESULT: RefCell<Option<Setup>> = const { RefCell::new(None) };
}

// Ninguém segura o RefCell durante uma chamada ao Windows: várias delas reentram na wndproc.
fn get() -> Option<State> {
    STATE.with(|s| s.borrow().clone())
}

fn update(f: impl FnOnce(&mut State)) {
    STATE.with(|s| {
        if let Some(state) = s.borrow_mut().as_mut() {
            f(state);
        }
    });
}

pub fn is_open() -> bool {
    get().is_some()
}

pub fn take_result() -> Option<Setup> {
    RESULT.with(|r| r.borrow_mut().take())
}

fn initial_lines(left: Monitor, right: Monitor, saved: Option<&Setup>) -> [[i32; 2]; 2] {
    let (lh, rh) = (left.bottom - left.top, right.bottom - right.top);
    let mut right_lines = [rh / 4, rh * 3 / 4];
    let mut left_lines = [lh / 4, lh * 3 / 4];
    if let Some(s) = saved.filter(|s| s.left == left && s.right == right) {
        let c = s.calibration;
        left_lines = right_lines.map(|y| ((y as f64 - c.offset) / c.scale).round() as i32);
        // Se a calibração salva jogar uma linha pra fora do monitor, ancora na esquerda.
        if left_lines.iter().any(|y| *y < 0 || *y >= lh) {
            left_lines = [lh / 3, lh * 2 / 3];
            right_lines = left_lines.map(|y| (c.scale * y as f64 + c.offset).round() as i32);
        }
    }
    [left_lines.map(|y| y.clamp(0, lh - 1)), right_lines.map(|y| y.clamp(0, rh - 1))]
}

pub fn open(owner: HWND, left: Monitor, right: Monitor, saved: Option<&Setup>) {
    if is_open() {
        return;
    }
    let monitors = [left, right];
    let class = wide("ScreenAlignCalibration");
    let mut windows = [ptr::null_mut(); 2];
    unsafe {
        let instance = GetModuleHandleW(ptr::null());
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(wndproc);
        wc.hInstance = instance;
        wc.lpszClassName = class.as_ptr();
        wc.hCursor = LoadCursorW(ptr::null_mut(), IDC_SIZENS);
        RegisterClassW(&wc);
        for (i, m) in monitors.iter().enumerate() {
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
                class.as_ptr(),
                wide("ScreenAlign: calibração").as_ptr(),
                WS_POPUP,
                m.left,
                m.top,
                m.right - m.left,
                m.bottom - m.top,
                ptr::null_mut(),
                ptr::null_mut(),
                instance,
                ptr::null(),
            );
            SetLayeredWindowAttributes(hwnd, 0, 215, LWA_ALPHA);
            windows[i] = hwnd;
        }
    }
    let state = State {
        owner,
        windows,
        monitors,
        lines: initial_lines(left, right, saved),
        selected: (0, 0),
        dragging: false,
        error: false,
    };
    STATE.with(|s| *s.borrow_mut() = Some(state));
    unsafe {
        for hwnd in windows {
            ShowWindow(hwnd, SW_SHOW);
        }
        SetForegroundWindow(windows[1]);
    }
}

pub fn cancel() {
    finish(None);
}

fn finish(result: Option<Setup>) {
    let Some(state) = STATE.with(|s| s.borrow_mut().take()) else { return };
    RESULT.with(|r| *r.borrow_mut() = result);
    unsafe {
        ReleaseCapture();
        for hwnd in state.windows {
            DestroyWindow(hwnd);
        }
        PostMessageW(state.owner, WM_CALIBRATION_DONE, 0, 0);
    }
}

fn redraw() {
    if let Some(s) = get() {
        for hwnd in s.windows {
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
        }
    }
}

fn move_line(side: usize, line: usize, y: i32) {
    update(|s| {
        let h = s.monitors[side].bottom - s.monitors[side].top;
        s.lines[side][line] = y.clamp(0, h - 1);
        s.error = false;
    });
    redraw();
}

fn confirm() {
    let Some(s) = get() else { return };
    match Calibration::from_lines(s.lines[0], s.lines[1]) {
        Some(calibration) => {
            finish(Some(Setup { left: s.monitors[0], right: s.monitors[1], calibration }))
        }
        None => {
            update(|s| s.error = true);
            redraw();
        }
    }
}

fn key(vk: u16) {
    let Some(s) = get() else { return };
    let (side, line) = s.selected;
    let step = if unsafe { GetKeyState(VK_SHIFT as i32) } < 0 { 10 } else { 1 };
    match vk {
        VK_ESCAPE => finish(None),
        VK_RETURN => confirm(),
        VK_UP => move_line(side, line, s.lines[side][line] - step),
        VK_DOWN => move_line(side, line, s.lines[side][line] + step),
        VK_TAB => {
            let next = (side * 2 + line + 1) % 4;
            update(|s| s.selected = (next / 2, next % 2));
            redraw();
        }
        _ => {}
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let side = get().and_then(|s| s.windows.iter().position(|w| *w == hwnd));
    let Some(side) = side else { return DefWindowProcW(hwnd, msg, wparam, lparam) };
    let y = (lparam >> 16) as i16 as i32;
    match msg {
        WM_LBUTTONDOWN => {
            let s = get().unwrap();
            let [a, b] = s.lines[side];
            let line = if (y - a).abs() <= (y - b).abs() { 0 } else { 1 };
            update(|s| {
                s.selected = (side, line);
                s.dragging = true;
            });
            SetCapture(hwnd);
            move_line(side, line, y);
        }
        WM_MOUSEMOVE => {
            if let Some(s) = get().filter(|s| s.dragging && s.selected.0 == side) {
                move_line(side, s.selected.1, y);
            }
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            update(|s| s.dragging = false);
            if msg == WM_LBUTTONUP {
                ReleaseCapture();
            }
        }
        WM_KEYDOWN => key(wparam as u16),
        WM_CLOSE => finish(None),
        WM_ERASEBKGND => return 1,
        WM_PAINT => paint(hwnd, side),
        _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
    }
    0
}

unsafe fn fill(dc: HDC, rect: RECT, color: u32) {
    let brush = CreateSolidBrush(color);
    FillRect(dc, &rect, brush);
    DeleteObject(brush);
}

unsafe fn text(dc: HDC, s: &str, mut rect: RECT, size: i32, color: u32, format: u32) {
    let font = CreateFontW(
        -size, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, CLEARTYPE_QUALITY as u32, 0,
        wide("Segoe UI").as_ptr(),
    );
    let old = SelectObject(dc, font);
    SetTextColor(dc, color);
    SetBkMode(dc, TRANSPARENT as i32);
    let w = wide(s);
    DrawTextW(dc, w.as_ptr(), -1, &mut rect, format);
    SelectObject(dc, old);
    DeleteObject(font);
}

unsafe fn paint(hwnd: HWND, side: usize) {
    let Some(s) = get() else { return };
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let screen = BeginPaint(hwnd, &mut ps);
    let m = s.monitors[side];
    let (w, h) = (m.right - m.left, m.bottom - m.top);

    let dc = CreateCompatibleDC(screen);
    let bitmap = CreateCompatibleBitmap(screen, w, h);
    let old = SelectObject(dc, bitmap);
    fill(dc, RECT { left: 0, top: 0, right: w, bottom: h }, 0x00181412);

    for (i, y) in s.lines[side].into_iter().enumerate() {
        let half = if s.selected == (side, i) { 3 } else { 1 };
        fill(dc, RECT { left: 0, top: y - half, right: w, bottom: y + half + 1 }, COLORS[i]);
        // O rótulo fica junto da borda entre os monitores, que é pra onde se olha.
        let (left, right, align) =
            if side == 0 { (w - 70, w - 18, DT_RIGHT) } else { (18, 70, DT_LEFT) };
        let top = if y > 50 { y - 46 } else { y + 8 };
        text(dc, NAMES[i], RECT { left, top, right, bottom: top + 40 }, 32, COLORS[i], align);
    }

    let mid = h / 2;
    let body = "Arraste as linhas até A continuar reta de uma tela pra outra, e B também.\n\
                Olhe para os monitores, não para os números.\n\n\
                ↑ ↓  ajuste fino (Shift: 10 px)      Tab  trocar de linha\n\
                Enter  salvar      Esc  cancelar";
    let area = RECT { left: 40, top: mid - 90, right: w - 40, bottom: mid + 110 };
    text(dc, body, area, 22, 0x00E8E4E0, DT_CENTER);
    if s.error {
        let area = RECT { left: 40, top: mid + 130, right: w - 40, bottom: mid + 200 };
        let msg = "Não deu pra calcular com essas linhas.\n\
                   Afaste A e B uma da outra e mantenha A e B na mesma ordem nas duas telas.";
        text(dc, msg, area, 22, 0x006060FF, DT_CENTER);
    }

    BitBlt(screen, 0, 0, w, h, dc, 0, 0, SRCCOPY);
    SelectObject(dc, old);
    DeleteObject(bitmap);
    DeleteDC(dc);
    EndPaint(hwnd, &ps);
}
