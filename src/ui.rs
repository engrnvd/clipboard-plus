//! A plain Win32 window drawn with GDI, to keep memory low.

use crate::history::{History, Tab};
use std::{cell::RefCell, mem::zeroed, path::PathBuf, ptr::null, ptr::null_mut};
use windows_sys::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{
            DataExchange::*, LibraryLoader::GetModuleHandleW, Memory::*, Ole::CF_UNICODETEXT,
            Threading::CreateMutexW,
        },
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

const CLASS_NAME: PCWSTR = w!("ClipboardPlusWindow");
const WM_APP_SHOW: u32 = WM_APP + 1;
const HOTKEY_ID: i32 = 1;
const TIMER_PASTE: usize = 1;
const TIMER_CAPTURE: usize = 2;
const CAPTURE_ATTEMPTS: u32 = 5;
/// Larger copies are not kept, so that history cannot grow memory without bound.
const MAX_TEXT_UNITS: usize = 1 << 20;

// Layout in pixels at 96 DPI.
const WIDTH: i32 = 450;
const HEIGHT: i32 = 760;
const HEADER: i32 = 40;
const TABS: i32 = 40;
const ROW: i32 = 30;
const PADDING: i32 = 16;
const TAB_WIDTH: i32 = 90;

struct App {
    history: History,
    path: PathBuf,
    tab: Tab,
    /// Index into the history, not into the visible tab.
    selected: Option<usize>,
    /// First visible row of the current tab.
    scroll: usize,
    /// The window to paste into.
    target: HWND,
    dpi: i32,
    font: HFONT,
    capture_attempts: u32,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Runs `f` on the app state. Never call anything that can send a window message
/// from inside `f`: the window procedure would re-enter and find the state busy.
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|app| app.try_borrow_mut().ok()?.as_mut().map(f))
}

impl App {
    fn scale(&self, value: i32) -> i32 {
        value * self.dpi / 96
    }

    fn save(&self) {
        // There is nowhere useful to report a failure; the next change retries.
        let _ = self.history.save(&self.path);
    }

    fn visible_rows(&self, client_height: i32) -> usize {
        ((client_height - self.scale(HEADER + TABS)) / self.scale(ROW)).max(1) as usize
    }

    /// Makes sure the selection is on the current tab.
    fn fix_selection(&mut self) {
        let indices = self.history.indices(self.tab);
        if !self.selected.is_some_and(|s| indices.contains(&s)) {
            self.selected = indices.first().copied();
        }
    }

    fn scroll_to_selection(&mut self, rows: usize) {
        let indices = self.history.indices(self.tab);
        if let Some(position) = indices.iter().position(|&i| Some(i) == self.selected) {
            self.scroll = self
                .scroll
                .min(position)
                .max((position + 1).saturating_sub(rows));
        }
        self.scroll = self.scroll.min(indices.len().saturating_sub(rows));
    }

    fn move_selection(&mut self, step: isize) {
        let indices = self.history.indices(self.tab);
        if indices.is_empty() {
            return;
        }
        let current = indices
            .iter()
            .position(|&i| Some(i) == self.selected)
            .unwrap_or(0);
        let next = (current as isize + step).rem_euclid(indices.len() as isize);
        self.selected = Some(indices[next as usize]);
    }

    fn select_tab(&mut self, tab: Tab) {
        self.tab = tab;
        self.scroll = 0;
        self.fix_selection();
    }

    fn capture(&mut self, text: String) {
        // Adding can shift or drop items, so find the selection again by its text.
        let selected = self
            .selected
            .and_then(|i| self.history.get(i))
            .map(|item| item.text.clone());
        if self.history.add(text) {
            self.selected = selected.and_then(|t| self.history.position(&t));
            self.fix_selection();
            self.save();
        }
    }

    /// Removes the selected item and returns its text.
    fn delete_selected(&mut self) -> Option<String> {
        let index = self.selected?;
        let position = self
            .history
            .indices(self.tab)
            .iter()
            .position(|&i| i == index)?;
        let item = self.history.remove(index)?;
        let indices = self.history.indices(self.tab);
        self.selected = indices.get(position).or(indices.first()).copied();
        self.save();
        Some(item.text)
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn open_clipboard(hwnd: HWND) -> bool {
    unsafe { OpenClipboard(hwnd) != 0 }
}

/// True when the source (a password manager, say) asks not to be recorded.
fn is_private() -> bool {
    unsafe {
        let exclude = RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"));
        if IsClipboardFormatAvailable(exclude) != 0 {
            return true;
        }
        let include = RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory"));
        let handle = GetClipboardData(include);
        if handle.is_null() || GlobalSize(handle) < 4 {
            return false;
        }
        let data = GlobalLock(handle) as *const u32;
        if data.is_null() {
            return false;
        }
        let excluded = data.read_unaligned() == 0;
        GlobalUnlock(handle);
        excluded
    }
}

/// Reads text from a clipboard that is already open.
fn read_open_clipboard() -> Option<String> {
    unsafe {
        let handle = GetClipboardData(CF_UNICODETEXT as u32);
        if handle.is_null() {
            return None;
        }
        let data = GlobalLock(handle) as *const u16;
        if data.is_null() {
            return None;
        }
        let units = std::slice::from_raw_parts(data, GlobalSize(handle) / 2);
        let length = units.iter().position(|&u| u == 0).unwrap_or(units.len());
        let text = (length <= MAX_TEXT_UNITS).then(|| String::from_utf16_lossy(&units[..length]));
        GlobalUnlock(handle);
        text
    }
}

/// Returns false if the clipboard was busy and the read should be retried.
fn capture_clipboard(hwnd: HWND) -> bool {
    if !open_clipboard(hwnd) {
        return false;
    }
    let text = if is_private() {
        None
    } else {
        read_open_clipboard()
    };
    unsafe { CloseClipboard() };
    if let Some(text) = text {
        with_app(|app| app.capture(text));
        unsafe { InvalidateRect(hwnd, null(), 0) };
    }
    true
}

fn write_clipboard(hwnd: HWND, text: &str) -> bool {
    if !open_clipboard(hwnd) {
        return false;
    }
    let units = wide(text);
    let mut written = false;
    unsafe {
        EmptyClipboard();
        let handle = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2);
        if !handle.is_null() {
            let data = GlobalLock(handle) as *mut u16;
            if !data.is_null() {
                data.copy_from_nonoverlapping(units.as_ptr(), units.len());
                GlobalUnlock(handle);
                // On success the system owns the memory.
                written = !SetClipboardData(CF_UNICODETEXT as u32, handle).is_null();
            }
            if !written {
                GlobalFree(handle);
            }
        }
        CloseClipboard();
    }
    written
}

/// Empties the clipboard if it still holds `text`, so a deleted item stays deleted.
fn clear_clipboard_if(hwnd: HWND, text: &str) {
    if open_clipboard(hwnd) {
        if read_open_clipboard().as_deref() == Some(text) {
            unsafe { EmptyClipboard() };
        }
        unsafe { CloseClipboard() };
    }
}

/// Centers the window on the monitor under the mouse and gives it focus.
fn show(hwnd: HWND) {
    unsafe {
        let foreground = GetForegroundWindow();
        let mut cursor: POINT = zeroed();
        GetCursorPos(&mut cursor);
        let mut monitor: MONITORINFO = zeroed();
        monitor.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(
            MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        );
        let area = monitor.rcWork;

        // Move there first, so that the window reports that monitor's DPI.
        SetWindowPos(
            hwnd,
            null_mut(),
            area.left,
            area.top,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        let dpi = GetDpiForWindow(hwnd) as i32;
        let width = (WIDTH * dpi / 96).min(area.right - area.left);
        let height = (HEIGHT * dpi / 96).min(area.bottom - area.top);

        with_app(|app| {
            if foreground != hwnd {
                app.target = foreground;
            }
            if app.dpi != dpi || app.font.is_null() {
                app.dpi = dpi;
                if !app.font.is_null() {
                    DeleteObject(app.font);
                }
                app.font = create_font(app.scale(15));
            }
            app.fix_selection();
            let rows = app.visible_rows(height);
            app.scroll_to_selection(rows);
        });

        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            area.left + (area.right - area.left - width) / 2,
            area.top + (area.bottom - area.top - height) / 2,
            width,
            height,
            SWP_SHOWWINDOW,
        );
        SetForegroundWindow(hwnd);
        InvalidateRect(hwnd, null(), 0);
    }
}

fn create_font(height: i32) -> HFONT {
    unsafe {
        CreateFontW(
            -height,
            0,
            0,
            0,
            FW_NORMAL as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            DEFAULT_PITCH as u32,
            w!("Segoe UI"),
        )
    }
}

/// Hides the window, puts the selected text on the clipboard and schedules Ctrl+V.
fn paste(hwnd: HWND) {
    let selected = with_app(|app| {
        let item = app.history.get(app.selected?)?;
        Some((item.text.clone(), app.target))
    });
    let Some(Some((text, target))) = selected else {
        return;
    };
    unsafe {
        ShowWindow(hwnd, SW_HIDE);
        if write_clipboard(hwnd, &text) && !target.is_null() {
            SetForegroundWindow(target);
            SetTimer(hwnd, TIMER_PASTE, 100, None);
        }
    }
}

fn send_ctrl_v() {
    let key = |vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS| {
        let mut input: INPUT = unsafe { zeroed() };
        input.r#type = INPUT_KEYBOARD;
        input.Anonymous.ki = KEYBDINPUT {
            wVk: vk,
            wScan: 0,
            dwFlags: flags,
            time: 0,
            dwExtraInfo: 0,
        };
        input
    };
    let inputs = [
        key(VK_CONTROL, 0),
        key(VK_V, 0),
        key(VK_V, KEYEVENTF_KEYUP),
        key(VK_CONTROL, KEYEVENTF_KEYUP),
    ];
    unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            size_of::<INPUT>() as i32,
        )
    };
}

fn key_down(hwnd: HWND, key: VIRTUAL_KEY) {
    let ctrl = unsafe { GetKeyState(VK_CONTROL as i32) } < 0;
    let mut client: RECT = unsafe { zeroed() };
    unsafe { GetClientRect(hwnd, &mut client) };
    match key {
        VK_ESCAPE => unsafe {
            ShowWindow(hwnd, SW_HIDE);
            return;
        },
        VK_RETURN => return paste(hwnd),
        VK_DELETE => {
            if let Some(Some(text)) = with_app(App::delete_selected) {
                clear_clipboard_if(hwnd, &text);
            }
        }
        VK_UP => drop(with_app(|app| app.move_selection(-1))),
        VK_DOWN => drop(with_app(|app| app.move_selection(1))),
        VK_LEFT | VK_RIGHT => drop(with_app(|app| {
            // Ctrl pins (right) or unpins (left); either way the tab then changes.
            if let (true, Some(index)) = (ctrl, app.selected) {
                app.history.set_pinned(index, key == VK_RIGHT);
                app.save();
            }
            app.select_tab(app.tab.other());
        })),
        _ => return,
    }
    with_app(|app| {
        let rows = app.visible_rows(client.bottom);
        app.scroll_to_selection(rows);
    });
    unsafe { InvalidateRect(hwnd, null(), 0) };
}

fn click(hwnd: HWND, x: i32, y: i32) {
    let paste_item = with_app(|app| {
        let top = app.scale(HEADER + TABS);
        if y >= top {
            let row = app.scroll + ((y - top) / app.scale(ROW)) as usize;
            let index = app.history.indices(app.tab).get(row).copied();
            app.selected = index.or(app.selected);
            return index.is_some();
        }
        let column = (x - app.scale(8)) / app.scale(TAB_WIDTH);
        if y >= app.scale(HEADER) && x >= app.scale(8) && column < 2 {
            app.select_tab(if column == 0 {
                Tab::Recent
            } else {
                Tab::Pinned
            });
        }
        false
    });
    if paste_item == Some(true) {
        paste(hwnd);
    } else {
        unsafe { InvalidateRect(hwnd, null(), 0) };
    }
}

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

fn fill(dc: HDC, rect: RECT, color: COLORREF) {
    unsafe {
        SetDCBrushColor(dc, color);
        FillRect(dc, &rect, GetStockObject(DC_BRUSH) as HBRUSH);
    }
}

fn text(dc: HDC, value: &str, mut rect: RECT, color: COLORREF, format: DRAW_TEXT_FORMAT) {
    // One line is shown, so only the start of a long item is worth converting.
    let mut units: Vec<u16> = value
        .chars()
        .take(300)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .encode_utf16()
        .collect();
    unsafe {
        SetTextColor(dc, color);
        DrawTextW(
            dc,
            units.as_mut_ptr(),
            units.len() as i32,
            &mut rect,
            format | DT_NOPREFIX,
        );
    }
}

fn draw(app: &App, dc: HDC, client: RECT) {
    const WHITE: COLORREF = rgb(255, 255, 255);
    const GREEN: COLORREF = rgb(22, 163, 74);
    const HIGHLIGHT: COLORREF = rgb(220, 252, 231);
    const GREY: COLORREF = rgb(243, 244, 246);
    const LINE: COLORREF = rgb(229, 231, 235);
    const INK: COLORREF = rgb(17, 24, 39);
    const MUTED: COLORREF = rgb(75, 85, 99);
    let s = |v| app.scale(v);
    let line = DT_SINGLELINE | DT_VCENTER;
    let row = |top: i32, height: i32| RECT {
        left: 0,
        top,
        right: client.right,
        bottom: top + height,
    };
    let inset = |r: RECT| RECT {
        left: r.left + s(PADDING),
        right: r.right - s(PADDING),
        ..r
    };

    unsafe {
        SelectObject(dc, app.font);
        SetBkMode(dc, TRANSPARENT as i32);
    }
    fill(dc, client, WHITE);

    let header = row(0, s(HEADER));
    fill(dc, header, GREEN);
    text(dc, "Clipboard Plus", inset(header), WHITE, line);

    let tabs = row(s(HEADER), s(TABS) - s(8));
    fill(dc, tabs, GREY);
    fill(dc, row(tabs.bottom - 1, 1), LINE);
    for (column, (tab, label)) in [(Tab::Recent, "Recent"), (Tab::Pinned, "Pinned")]
        .into_iter()
        .enumerate()
    {
        let left = s(8) + column as i32 * s(TAB_WIDTH);
        let rect = RECT {
            left,
            top: tabs.top + s(6),
            right: left + s(TAB_WIDTH),
            bottom: tabs.bottom,
        };
        if tab == app.tab {
            fill(dc, rect, WHITE);
        }
        text(dc, label, rect, INK, line | DT_CENTER);
    }

    let indices = app.history.indices(app.tab);
    let top = s(HEADER + TABS);
    if indices.is_empty() {
        let message = match app.tab {
            Tab::Recent => "Your copied text will appear here automatically.",
            Tab::Pinned => "Press Ctrl+Right on a recent item to pin it.",
        };
        text(dc, message, inset(row(top, s(ROW))), MUTED, line);
    }
    let rows = app.visible_rows(client.bottom) + 1;
    for (n, &index) in indices.iter().skip(app.scroll).take(rows).enumerate() {
        let rect = row(top + n as i32 * s(ROW), s(ROW));
        if app.selected == Some(index) {
            fill(dc, rect, HIGHLIGHT);
        }
        fill(dc, row(rect.bottom - 1, 1), LINE);
        if let Some(item) = app.history.get(index) {
            text(dc, &item.text, inset(rect), INK, line | DT_END_ELLIPSIS);
        }
    }
}

/// Draws off screen and copies the result, to avoid flicker. The buffer is freed
/// straight away rather than held between paints.
fn paint(hwnd: HWND) {
    unsafe {
        let mut paint: PAINTSTRUCT = zeroed();
        let screen = BeginPaint(hwnd, &mut paint);
        let mut client: RECT = zeroed();
        GetClientRect(hwnd, &mut client);
        let dc = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, client.right, client.bottom);
        let previous = SelectObject(dc, bitmap);
        with_app(|app| draw(app, dc, client));
        BitBlt(screen, 0, 0, client.right, client.bottom, dc, 0, 0, SRCCOPY);
        SelectObject(dc, previous);
        DeleteObject(bitmap);
        DeleteDC(dc);
        EndPaint(hwnd, &paint);
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_HOTKEY | WM_APP_SHOW => show(hwnd),
        WM_CLIPBOARDUPDATE => {
            with_app(|app| app.capture_attempts = CAPTURE_ATTEMPTS);
            // Wait briefly: the program that copied may still hold the clipboard.
            SetTimer(hwnd, TIMER_CAPTURE, 50, None);
        }
        WM_TIMER if wparam == TIMER_CAPTURE => {
            let gave_up = with_app(|app| {
                app.capture_attempts = app.capture_attempts.saturating_sub(1);
                app.capture_attempts == 0
            });
            if capture_clipboard(hwnd) || gave_up != Some(false) {
                KillTimer(hwnd, TIMER_CAPTURE);
            }
        }
        WM_TIMER if wparam == TIMER_PASTE => {
            KillTimer(hwnd, TIMER_PASTE);
            // Never type into a window other than the one the user came from.
            if with_app(|app| app.target) == Some(GetForegroundWindow()) {
                send_ctrl_v();
            }
        }
        WM_KEYDOWN => key_down(hwnd, wparam as VIRTUAL_KEY),
        WM_LBUTTONUP => click(
            hwnd,
            (lparam & 0xffff) as i16 as i32,
            ((lparam >> 16) & 0xffff) as i16 as i32,
        ),
        WM_MOUSEWHEEL => {
            let up = ((wparam >> 16) as u16 as i16) > 0;
            let mut client: RECT = zeroed();
            GetClientRect(hwnd, &mut client);
            with_app(|app| {
                let count = app.history.indices(app.tab).len();
                let last = count.saturating_sub(app.visible_rows(client.bottom));
                app.scroll = if up {
                    app.scroll.saturating_sub(3)
                } else {
                    (app.scroll + 3).min(last)
                };
            });
            InvalidateRect(hwnd, null(), 0);
        }
        WM_ACTIVATE if wparam as u32 & 0xffff == WA_INACTIVE => {
            ShowWindow(hwnd, SW_HIDE);
        }
        WM_PAINT => paint(hwnd),
        WM_ERASEBKGND => return 1,
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(hwnd, message, wparam, lparam),
    }
    0
}

fn history_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_default();
    base.join("ClipboardPlus").join("history.json")
}

pub fn run() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        // A second launch just opens the running instance.
        CreateMutexW(null(), 0, w!("ClipboardPlusSingleInstance"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let running = FindWindowW(CLASS_NAME, null());
            if !running.is_null() {
                AllowSetForegroundWindow(ASFW_ANY);
                PostMessageW(running, WM_APP_SHOW, 0, 0);
            }
            return;
        }

        let path = history_path();
        let history = History::load(&path);
        APP.with(|app| {
            *app.borrow_mut() = Some(App {
                history,
                path,
                tab: Tab::Recent,
                selected: None,
                scroll: 0,
                target: null_mut(),
                dpi: 96,
                font: null_mut(),
                capture_attempts: 0,
            })
        });

        let instance = GetModuleHandleW(null());
        let mut class: WNDCLASSW = zeroed();
        class.lpfnWndProc = Some(window_proc);
        class.hInstance = instance;
        class.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        class.hIcon = LoadIconW(instance, 1 as PCWSTR);
        class.lpszClassName = CLASS_NAME;
        RegisterClassW(&class);

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            CLASS_NAME,
            w!("Clipboard Plus"),
            WS_POPUP | WS_BORDER,
            0,
            0,
            WIDTH,
            HEIGHT,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return;
        }
        AddClipboardFormatListener(hwnd);
        if RegisterHotKey(
            hwnd,
            HOTKEY_ID,
            MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT,
            VK_V as u32,
        ) == 0
        {
            MessageBoxW(
                null_mut(),
                w!("Ctrl+Shift+V is already used by another program. Launch Clipboard Plus again to open your history."),
                w!("Clipboard Plus"),
                MB_ICONWARNING,
            );
        }
        capture_clipboard(hwnd);
        show(hwnd);

        let mut message: MSG = zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}
