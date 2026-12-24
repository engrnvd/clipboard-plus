//! A plain Win32 window drawn with GDI, to keep memory low.

use crate::canvas::Canvas;
use crate::history::{History, Item, Tab};
use crate::picture::{self, Bitmap, Store};
use crate::theme::{self, Theme};
use std::{cell::RefCell, mem::zeroed, path::PathBuf, ptr::null, ptr::null_mut};
use windows_sys::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{
            DataExchange::*,
            LibraryLoader::GetModuleHandleW,
            Memory::*,
            Ole::{CF_BITMAP, CF_DIB, CF_UNICODETEXT},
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
const HEADER: i32 = 48;
const TABS: i32 = 44;
const ROW: i32 = 36;
const IMAGE_ROW: i32 = 72;
/// Space between the window edge and a row's highlight.
const MARGIN: i32 = 8;
/// Space between the window edge and text.
const PADDING: i32 = 20;
const TAB_WIDTH: i32 = 96;

struct App {
    history: History,
    path: PathBuf,
    images: Store,
    tab: Tab,
    /// Index into the history, not into the visible tab.
    selected: Option<usize>,
    /// First visible row of the current tab.
    scroll: usize,
    /// The window to paste into.
    target: HWND,
    dpi: i32,
    font: HFONT,
    title_font: HFONT,
    theme: &'static Theme,
    /// Whether the system draws the window's border (Windows 11).
    system_border: bool,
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

    fn row_height(&self, index: usize) -> i32 {
        let image = self
            .history
            .get(index)
            .is_some_and(|item| item.image.is_some());
        self.scale(if image { IMAGE_ROW } else { ROW })
    }

    /// The first row from which everything up to `end` fits in the window.
    fn first_fitting(&self, indices: &[usize], end: usize, client_height: i32) -> usize {
        let mut room = client_height - self.scale(HEADER + TABS);
        let mut first = end;
        while first > 0 && self.row_height(indices[first - 1]) <= room {
            first -= 1;
            room -= self.row_height(indices[first]);
        }
        // Always show at least one row.
        first.min(end.saturating_sub(1))
    }

    fn max_scroll(&self, client_height: i32) -> usize {
        let indices = self.history.indices(self.tab);
        self.first_fitting(&indices, indices.len(), client_height)
    }

    /// The row and history index under a point, `y` pixels from the top.
    fn row_at(&self, y: i32) -> Option<usize> {
        let mut top = self.scale(HEADER + TABS);
        for index in self.history.indices(self.tab).into_iter().skip(self.scroll) {
            let bottom = top + self.row_height(index);
            if (top..bottom).contains(&y) {
                return Some(index);
            }
            top = bottom;
        }
        None
    }

    /// Makes sure the selection is on the current tab.
    fn fix_selection(&mut self) {
        let indices = self.history.indices(self.tab);
        if !self.selected.is_some_and(|s| indices.contains(&s)) {
            self.selected = indices.first().copied();
        }
    }

    fn scroll_to_selection(&mut self, client_height: i32) {
        let indices = self.history.indices(self.tab);
        if let Some(position) = indices.iter().position(|&i| Some(i) == self.selected) {
            let first = self.first_fitting(&indices, position + 1, client_height);
            self.scroll = self.scroll.min(position).max(first);
        }
        self.scroll = self.scroll.min(self.max_scroll(client_height));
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

    fn capture(&mut self, grab: Grab) {
        // Adding can shift or drop items, so find the selection again by content.
        let selected = self.selected.and_then(|i| self.history.get(i)).cloned();
        let dropped = match grab {
            Grab::Text(text) => self.history.add_text(text),
            Grab::Png(data) => self.capture_image(&data),
            Grab::Pixels(bitmap) => {
                picture::encode(&bitmap).and_then(|data| self.capture_image(&data))
            }
        };
        if let Some(dropped) = dropped {
            self.discard(&dropped);
            self.selected = selected.and_then(|item| self.history.position(&item));
            self.fix_selection();
            self.save();
        }
    }

    fn capture_image(&mut self, data: &[u8]) -> Option<Vec<Item>> {
        let image = picture::describe(data)?;
        let dropped = self.history.add_image(image)?;
        if self.images.save(image, data).is_err() {
            let added = self.history.indices(Tab::Recent).first().copied()?;
            self.history.remove(added);
            self.images.delete(image.id);
        }
        Some(dropped)
    }

    fn discard(&self, items: &[Item]) {
        for image in items.iter().filter_map(|item| item.image) {
            self.images.delete(image.id);
        }
    }

    /// Removes the selected item and returns it.
    fn delete_selected(&mut self) -> Option<Item> {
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
        Some(item)
    }
}

/// What was found on the clipboard.
enum Grab {
    Text(String),
    Png(Vec<u8>),
    Pixels(Bitmap),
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

fn png_format() -> u32 {
    unsafe { RegisterClipboardFormatW(w!("PNG")) }
}

/// Copies the bytes of one format from a clipboard that is already open.
fn read_open_bytes(format: u32) -> Option<Vec<u8>> {
    unsafe {
        let handle = GetClipboardData(format);
        if handle.is_null() {
            return None;
        }
        let data = GlobalLock(handle) as *const u8;
        if data.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(data, GlobalSize(handle)).to_vec();
        GlobalUnlock(handle);
        Some(bytes)
    }
}

/// Reads any bitmap on an open clipboard as 32-bit pixels, letting GDI convert.
fn read_open_bitmap() -> Option<Bitmap> {
    unsafe {
        let handle = GetClipboardData(CF_BITMAP as u32) as HBITMAP;
        if handle.is_null() {
            return None;
        }
        let mut info: BITMAP = zeroed();
        if GetObjectW(handle, size_of::<BITMAP>() as i32, (&raw mut info).cast()) == 0 {
            return None;
        }
        let (width, height) = (info.bmWidth.max(0) as u32, info.bmHeight.unsigned_abs());
        let pixels = width as usize * height as usize;
        if pixels == 0 || pixels > picture::MAX_PIXELS {
            return None;
        }
        let mut header = bitmap_info(width, -(height as i32));
        let mut bgra = vec![0; pixels * 4];
        let dc = GetDC(null_mut());
        let lines = GetDIBits(
            dc,
            handle,
            0,
            height,
            bgra.as_mut_ptr().cast(),
            &mut header,
            DIB_RGB_COLORS,
        );
        ReleaseDC(null_mut(), dc);
        (lines == height as i32).then_some(Bitmap {
            width,
            height,
            bgra,
        })
    }
}

/// Describes 32-bit pixels. A negative height means the top row comes first.
fn bitmap_info(width: u32, height: i32) -> BITMAPINFO {
    let mut info: BITMAPINFO = unsafe { zeroed() };
    info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = width as i32;
    info.bmiHeader.biHeight = height;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    info.bmiHeader.biCompression = BI_RGB;
    info
}

/// Text wins over an image: spreadsheets and documents offer both for a copy.
fn read_open_content() -> Option<Grab> {
    if unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT as u32) } != 0 {
        return read_open_clipboard().map(Grab::Text);
    }
    // A PNG, where offered, is already compressed and keeps transparency.
    if let Some(data) = read_open_bytes(png_format()) {
        if picture::describe(&data).is_some() {
            return Some(Grab::Png(data));
        }
    }
    read_open_bitmap().map(Grab::Pixels)
}

/// Returns false if the clipboard was busy and the read should be retried.
fn capture_clipboard(hwnd: HWND) -> bool {
    if !open_clipboard(hwnd) {
        return false;
    }
    let grab = if is_private() {
        None
    } else {
        read_open_content()
    };
    unsafe { CloseClipboard() };
    if let Some(grab) = grab {
        with_app(|app| app.capture(grab));
        unsafe { InvalidateRect(hwnd, null(), 0) };
    }
    true
}

/// Puts one format on a clipboard that is open and has been emptied.
fn set_open_bytes(format: u32, bytes: &[u8]) -> bool {
    unsafe {
        let handle = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
        if handle.is_null() {
            return false;
        }
        let data = GlobalLock(handle) as *mut u8;
        if !data.is_null() {
            data.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
            GlobalUnlock(handle);
            // On success the system owns the memory.
            if !SetClipboardData(format, handle).is_null() {
                return true;
            }
        }
        GlobalFree(handle);
        false
    }
}

/// Replaces the clipboard with the given formats.
fn write_clipboard(hwnd: HWND, formats: &[(u32, Vec<u8>)]) -> bool {
    if !open_clipboard(hwnd) {
        return false;
    }
    unsafe { EmptyClipboard() };
    let mut written = !formats.is_empty();
    for (format, bytes) in formats {
        written &= set_open_bytes(*format, bytes);
    }
    unsafe { CloseClipboard() };
    written
}

/// The clipboard formats that reproduce an item.
fn formats_for(item: &Item, png: Option<Vec<u8>>) -> Vec<(u32, Vec<u8>)> {
    if item.image.is_none() {
        let bytes = wide(&item.text)
            .iter()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        return vec![(CF_UNICODETEXT as u32, bytes)];
    }
    let Some(png) = png else { return Vec::new() };
    let Some(mut bitmap) = picture::decode(&png) else {
        return Vec::new();
    };
    bitmap.flatten();
    // A DIB for programs that do not take PNG: a header, then rows bottom up.
    let header = bitmap_info(bitmap.width, bitmap.height as i32).bmiHeader;
    let header_size = size_of::<BITMAPINFOHEADER>();
    let mut dib = Vec::with_capacity(header_size + bitmap.bgra.len());
    dib.extend_from_slice(unsafe {
        std::slice::from_raw_parts((&raw const header).cast::<u8>(), header_size)
    });
    for row in bitmap.bgra.chunks_exact(bitmap.width as usize * 4).rev() {
        dib.extend_from_slice(row);
    }
    vec![(png_format(), png), (CF_DIB as u32, dib)]
}

/// Empties the clipboard if it still holds `item`, so a deleted item stays deleted.
fn clear_clipboard_if(hwnd: HWND, item: &Item) {
    if !open_clipboard(hwnd) {
        return;
    }
    let holds_it = match read_open_content() {
        Some(Grab::Text(text)) => item.image.is_none() && text == item.text,
        Some(Grab::Png(data)) => picture::describe(&data).map(|i| i.id) == item.image.map(|i| i.id),
        Some(Grab::Pixels(bitmap)) => {
            let found = picture::encode(&bitmap).and_then(|data| picture::describe(&data));
            found.map(|i| i.id) == item.image.map(|i| i.id)
        }
        None => false,
    };
    unsafe {
        if holds_it {
            EmptyClipboard();
        }
        CloseClipboard();
    }
}

/// Centers the window on the monitor under the mouse and gives it focus.
fn show(hwnd: HWND) {
    refresh_theme(hwnd);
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
                    DeleteObject(app.title_font);
                }
                app.font = create_font(app.scale(14), FW_NORMAL);
                app.title_font = create_font(app.scale(16), FW_SEMIBOLD);
            }
            app.fix_selection();
            app.scroll_to_selection(height);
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

fn create_font(height: i32, weight: u32) -> HFONT {
    unsafe {
        CreateFontW(
            -height,
            0,
            0,
            0,
            weight as i32,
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
        let item = app.history.get(app.selected?)?.clone();
        let png = item.image.and_then(|image| app.images.png(image.id));
        Some((item, png, app.target))
    });
    let Some(Some((item, png, target))) = selected else {
        return;
    };
    unsafe {
        ShowWindow(hwnd, SW_HIDE);
        let formats = formats_for(&item, png);
        // Leave the clipboard alone if the image file has gone missing.
        if !formats.is_empty() && write_clipboard(hwnd, &formats) && !target.is_null() {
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
        VK_DELETE | VK_BACK => {
            if let Some(Some(item)) = with_app(App::delete_selected) {
                clear_clipboard_if(hwnd, &item);
                with_app(|app| app.discard(std::slice::from_ref(&item)));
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
    with_app(|app| app.scroll_to_selection(client.bottom));
    unsafe { InvalidateRect(hwnd, null(), 0) };
}

fn click(hwnd: HWND, x: i32, y: i32) {
    let paste_item = with_app(|app| {
        if y >= app.scale(HEADER + TABS) {
            let index = app.row_at(y);
            app.selected = index.or(app.selected);
            return index.is_some();
        }
        let column = (x - app.scale(MARGIN)) / app.scale(TAB_WIDTH);
        if y >= app.scale(HEADER) && x >= app.scale(MARGIN) && column < 2 {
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

fn draw(app: &App, canvas: &mut Canvas, client: RECT) {
    let s = |v| app.scale(v);
    let theme = app.theme;
    let dc = canvas.dc;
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
        SelectObject(dc, app.title_font);
        SetBkMode(dc, TRANSPARENT as i32);
    }
    canvas.fill(client, 0, theme.background);

    // Header: a small accent mark and the name.
    let header = row(0, s(HEADER));
    let mark = RECT {
        left: s(PADDING),
        top: (header.bottom - s(10)) / 2,
        right: s(PADDING) + s(10),
        bottom: (header.bottom - s(10)) / 2 + s(10),
    };
    canvas.fill(mark, s(3), theme.accent);
    let title = RECT {
        left: mark.right + s(10),
        ..inset(header)
    };
    text(dc, "Clipboard Plus", title, theme.ink, line);
    unsafe { SelectObject(dc, app.font) };

    // Tabs: a segmented control.
    let track = RECT {
        left: s(MARGIN),
        top: s(HEADER),
        right: s(MARGIN) + 2 * s(TAB_WIDTH),
        bottom: s(HEADER + TABS - 10),
    };
    canvas.fill(track, s(9), theme.track);
    for (column, (tab, label)) in [(Tab::Recent, "Recent"), (Tab::Pinned, "Pinned")]
        .into_iter()
        .enumerate()
    {
        let left = track.left + column as i32 * s(TAB_WIDTH);
        let rect = RECT {
            left,
            right: left + s(TAB_WIDTH),
            ..track
        };
        let selected = tab == app.tab;
        if selected {
            let pill = RECT {
                left: rect.left + s(3),
                top: rect.top + s(3),
                right: rect.right - s(3),
                bottom: rect.bottom - s(3),
            };
            canvas.fill(
                RECT {
                    top: pill.top + 1,
                    bottom: pill.bottom + 1,
                    ..pill
                },
                s(7),
                theme.line,
            );
            canvas.fill(pill, s(7), theme.pill);
        }
        text(
            dc,
            label,
            rect,
            if selected { theme.ink } else { theme.muted },
            line | DT_CENTER,
        );
    }
    canvas.fill(row(s(HEADER + TABS) - 1, 1), 0, theme.divider);

    let indices = app.history.indices(app.tab);
    let top = s(HEADER + TABS);
    if indices.is_empty() {
        let message = match app.tab {
            Tab::Recent => "Your copied text and images will appear here.",
            Tab::Pinned => "Press Ctrl+Right on a recent item to pin it.",
        };
        text(
            dc,
            message,
            inset(row(top + s(24), s(ROW))),
            theme.muted,
            line | DT_CENTER,
        );
    }
    let mut y = top;
    for &index in indices.iter().skip(app.scroll) {
        if y >= client.bottom {
            break;
        }
        let rect = row(y, app.row_height(index));
        y = rect.bottom;
        let selected = app.selected == Some(index);
        let background = if selected {
            theme.highlight
        } else {
            theme.background
        };
        if selected {
            let card = RECT {
                left: s(MARGIN),
                top: rect.top + s(2),
                right: client.right - s(MARGIN),
                bottom: rect.bottom - s(2),
            };
            canvas.fill(card, s(8), background);
            let bar = RECT {
                left: card.left + s(3),
                top: card.top + s(8),
                right: card.left + s(6),
                bottom: card.bottom - s(8),
            };
            canvas.fill(bar, s(2), theme.accent);
        }
        let Some(item) = app.history.get(index) else {
            continue;
        };
        let Some(image) = item.image else {
            text(
                dc,
                &item.text,
                inset(rect),
                theme.ink,
                line | DT_END_ELLIPSIS,
            );
            continue;
        };
        let mut label = inset(rect);
        if let Some(thumb) = app.images.thumbnail(image.id) {
            label.left += draw_thumbnail(
                canvas,
                &thumb,
                label.left,
                rect,
                s(IMAGE_ROW - 18),
                s(6),
                (theme.line, background),
            ) + s(12);
        }
        let size = format!("Image {} × {}", image.width, image.height);
        text(dc, &size, label, theme.muted, line | DT_END_ELLIPSIS);
    }

    if !app.system_border {
        let edges = [
            RECT {
                bottom: 1,
                ..client
            },
            RECT {
                top: client.bottom - 1,
                ..client
            },
            RECT { right: 1, ..client },
            RECT {
                left: client.right - 1,
                ..client
            },
        ];
        for edge in edges {
            canvas.fill(edge, 0, theme.line);
        }
    }
}

/// Draws a thumbnail, with rounded corners and a hairline border, centered in
/// the row's height. Returns the width used.
fn draw_thumbnail(
    canvas: &mut Canvas,
    thumb: &Bitmap,
    left: i32,
    row: RECT,
    max_height: i32,
    radius: i32,
    (line, background): (COLORREF, COLORREF),
) -> i32 {
    let (width, height) = (thumb.width as i32, thumb.height as i32);
    // Shrink to the row; small images are left at their own size.
    let shown_height = height.min(max_height);
    let shown_width = (width * shown_height / height).clamp(1, (row.right - left) * 2 / 3);
    let shown_height = (height * shown_width / width).max(1);
    let top = row.top + (row.bottom - row.top - shown_height) / 2;
    let picture = RECT {
        left,
        top,
        right: left + shown_width,
        bottom: top + shown_height,
    };
    let border = RECT {
        left: picture.left - 1,
        top: picture.top - 1,
        right: picture.right + 1,
        bottom: picture.bottom + 1,
    };
    canvas.fill(border, radius + 1, line);
    let info = bitmap_info(thumb.width, -height);
    unsafe {
        SetStretchBltMode(canvas.dc, HALFTONE);
        StretchDIBits(
            canvas.dc,
            picture.left,
            picture.top,
            shown_width,
            shown_height,
            0,
            0,
            width,
            height,
            thumb.bgra.as_ptr().cast(),
            &info,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
    }
    canvas.round_off(picture, radius, line);
    // The mask also covered the border's own corners; restore the background there.
    canvas.round_off(border, radius + 1, background);
    shown_width + 1
}

/// Draws off screen and copies the result, to avoid flicker. The buffer is freed
/// straight away rather than held between paints.
fn paint(hwnd: HWND) {
    unsafe {
        let mut paint: PAINTSTRUCT = zeroed();
        let screen = BeginPaint(hwnd, &mut paint);
        let mut client: RECT = zeroed();
        GetClientRect(hwnd, &mut client);
        if let Some(mut canvas) = Canvas::new(screen, client.right, client.bottom) {
            with_app(|app| draw(app, &mut canvas, client));
            BitBlt(
                screen,
                0,
                0,
                client.right,
                client.bottom,
                canvas.dc,
                0,
                0,
                SRCCOPY,
            );
        }
        EndPaint(hwnd, &paint);
    }
}

/// Picks up a change between light and dark mode.
fn refresh_theme(hwnd: HWND) {
    let theme = theme::current();
    let rounded = round_window(hwnd);
    with_app(|app| {
        app.theme = theme;
        app.system_border = rounded;
    });
    unsafe { InvalidateRect(hwnd, null(), 0) };
}

/// Asks Windows 11 for rounded corners and a soft border. Returns false on
/// versions that cannot.
fn round_window(hwnd: HWND) -> bool {
    fn set(hwnd: HWND, attribute: i32, value: u32) -> bool {
        let size = size_of::<u32>() as u32;
        unsafe {
            DwmSetWindowAttribute(hwnd, attribute as u32, (&raw const value).cast(), size) >= 0
        }
    }
    let rounded = set(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND as u32);
    rounded && set(hwnd, DWMWA_BORDER_COLOR, theme::current().border)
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
                let last = app.max_scroll(client.bottom);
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
        WM_SETTINGCHANGE => refresh_theme(hwnd),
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
        let images = Store::new(path.with_file_name("images"));
        APP.with(|app| {
            *app.borrow_mut() = Some(App {
                history,
                path,
                images,
                tab: Tab::Recent,
                selected: None,
                scroll: 0,
                target: null_mut(),
                dpi: 96,
                font: null_mut(),
                title_font: null_mut(),
                theme: theme::current(),
                system_border: false,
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
            WS_POPUP,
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
