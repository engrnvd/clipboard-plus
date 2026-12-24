//! A plain Win32 window drawn with GDI, to keep memory low.

use crate::canvas::Canvas;
use crate::deleted::{Deleted, Digest};
use crate::help::{self, Button};
use crate::history::{self, History, Item, Tab};
use crate::hotkey::Hotkey;
use crate::picture::{self, Bitmap, Store};
use crate::startup;
use crate::sync::{Content, Entry, Incoming, Pin, SyncServer};
use crate::sync_tab;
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

/// Entries a phone deleted, and clipboard formats for what it copied.
type Received = (Vec<Item>, Option<Vec<(u32, Vec<u8>)>>);

const CLASS_NAME: PCWSTR = w!("ClipboardPlusWindow");
const WM_APP_SHOW: u32 = WM_APP + 1;
/// A phone connected, left or sent something.
const WM_APP_SYNC: u32 = WM_APP + 2;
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
    deleted: Deleted,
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
    hotkey: Hotkey,
    hotkey_path: PathBuf,
    /// Whether Windows has given us the shortcut.
    registered: bool,
    /// Waiting for the user to press a new shortcut.
    recording: bool,
    /// Why the last change of shortcut did not happen.
    problem: Option<String>,
    /// The Help tab button that Enter presses.
    focus: Button,
    /// Present once the Sync tab has been used.
    sync: Option<SyncServer>,
    /// The last content exchanged with phones, so it is not sent back.
    synced: u64,
    /// Whether "Sync all" was pressed since the Sync tab was opened.
    sent_all: bool,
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
        self.recording = false;
        self.sent_all = false;
        self.problem = None;
        self.fix_selection();
    }

    fn save_deleted(&self) {
        let _ = self.deleted.save(&self.path.with_file_name("deleted.json"));
    }

    /// Passes the record of deletions on, with `new` ones to tell phones now.
    fn share_deleted(&self, new: &[(Digest, u64)]) {
        if let Some(sync) = &self.sync {
            sync.set_deleted(self.deleted.list(), new);
        }
    }

    /// Passes on every pin choice, for phones that connect later.
    fn share_pins(&self) {
        if let Some(sync) = &self.sync {
            let chosen = self.history.items().iter().filter(|i| i.pinned_at > 0);
            sync.set_pins(
                chosen
                    .filter_map(|item| {
                        let digest = Self::content_of(&self.images, item)?.digest();
                        Some((digest, item.pinned, item.pinned_at))
                    })
                    .collect(),
            );
        }
    }

    /// Pins or unpins here and on the phones.
    fn pin(&mut self, index: usize, pinned: bool) {
        if !self.history.set_pinned(index, pinned) {
            return;
        }
        self.save();
        self.share_pins();
        let (Some(sync), Some(item)) = (&self.sync, self.history.get(index)) else {
            return;
        };
        let Some(content) = Self::content_of(&self.images, item) else {
            return;
        };
        let pin = (content.digest(), pinned, item.pinned_at);
        let entry = pinned.then(|| Entry {
            pinned,
            age: history::now().saturating_sub(item.at),
            content,
        });
        sync.send_pin(pin, entry);
    }

    /// Takes a phone's pin choices. True if any entry changed.
    fn pin_for(&mut self, pins: Vec<Pin>) -> bool {
        let now = history::now();
        let digests: Vec<Option<Digest>> = self
            .history
            .items()
            .iter()
            .map(|item| Self::content_of(&self.images, item).map(|c| c.digest()))
            .collect();
        let mut changed = false;
        for (digest, pinned, age) in pins {
            if let Some(index) = digests.iter().position(|d| *d == Some(digest)) {
                changed |= self
                    .history
                    .apply_pin(index, pinned, now.saturating_sub(age));
            }
        }
        if changed {
            self.share_pins();
        }
        changed
    }

    /// Copying something again takes back its deletion.
    fn revive(&mut self, content: &Content) {
        if !self.deleted.list().is_empty() && self.deleted.remove(&content.digest()) {
            self.save_deleted();
            self.share_deleted(&[]);
        }
    }

    /// An entry's content, as phones have it.
    fn content_of(images: &Store, item: &Item) -> Option<Content> {
        Some(match item.image {
            Some(image) => Content::Png(images.png(image.id)?),
            None => Content::Text(item.text.replace("\r\n", "\n")),
        })
    }

    /// Removes what a phone deleted and returns it.
    fn delete_for(&mut self, deletions: Vec<(Digest, u64)>) -> Vec<Item> {
        let now = history::now();
        for (digest, age) in deletions {
            self.deleted.add(digest, now.saturating_sub(age));
        }
        self.save_deleted();
        self.share_deleted(&[]);
        let mut removed = Vec::new();
        for index in (0..self.history.items().len()).rev() {
            let item = &self.history.items()[index];
            let gone = Self::content_of(&self.images, item)
                .is_some_and(|c| self.deleted.covers(&c.digest(), item.at));
            if gone {
                removed.extend(self.history.remove(index));
            }
        }
        self.discard(&removed);
        removed
    }

    fn capture(&mut self, grab: Grab) {
        // Adding can shift or drop items, so find the selection again by content.
        let selected = self.selected.and_then(|i| self.history.get(i)).cloned();
        let content = match grab {
            Grab::Text(text) => Content::Text(text.replace("\r\n", "\n")),
            Grab::Png(data) => Content::Png(data),
            Grab::Pixels(bitmap) => match picture::encode(&bitmap) {
                Some(data) => Content::Png(data),
                None => return,
            },
        };
        self.revive(&content);
        let mark = fingerprint(&content);
        if let Some(sync) = self.sync.as_ref().filter(|_| mark != self.synced) {
            sync.send(&content);
        }
        self.synced = mark;
        let dropped = match content {
            // The history keeps Windows line endings.
            Content::Text(text) => self.history.add_text(text.replace('\n', "\r\n")),
            Content::Png(data) => self.capture_image(&data),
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

    /// Records what phones sent. Returns what they deleted, and the clipboard
    /// formats for the newest copy.
    fn receive(&mut self) -> Option<Received> {
        let incoming = self.sync.as_ref()?.take_incoming();
        let selected = self.selected.and_then(|i| self.history.get(i)).cloned();
        let mut newest = None;
        let mut merged = false;
        let mut removed = Vec::new();
        for message in incoming {
            let content = match message {
                Incoming::Copy(content) => content,
                Incoming::Entry(entry) => {
                    merged |= self.merge(entry);
                    continue;
                }
                Incoming::SendAll => {
                    self.send_all(false);
                    continue;
                }
                Incoming::Pins(pins) => {
                    merged |= self.pin_for(pins);
                    continue;
                }
                Incoming::Deleted(deletions) => {
                    let gone = self.delete_for(deletions);
                    if !gone.is_empty() {
                        merged = true;
                        // What was to go on the clipboard may be among them.
                        newest = None;
                        self.synced = 0;
                        removed.extend(gone);
                    }
                    continue;
                }
            };
            self.revive(&content);
            let mark = fingerprint(&content);
            let (item, png, dropped) = match content {
                Content::Text(text) => {
                    if text.is_empty() || text.len() > MAX_TEXT_UNITS {
                        continue;
                    }
                    let item = Item {
                        text: text.replace('\n', "\r\n"),
                        image: None,
                        pinned: false,
                        pinned_at: 0,
                        at: 0,
                    };
                    let dropped = self.history.add_text(item.text.clone());
                    (item, None, dropped)
                }
                Content::Png(data) => {
                    let Some(image) = picture::describe(&data) else {
                        continue;
                    };
                    let item = Item {
                        text: String::new(),
                        image: Some(image),
                        pinned: false,
                        pinned_at: 0,
                        at: 0,
                    };
                    let dropped = self.capture_image(&data);
                    (item, Some(data), dropped)
                }
            };
            self.discard(&dropped.unwrap_or_default());
            self.synced = mark;
            newest = Some(formats_for(&item, png));
        }
        if merged {
            self.selected = selected.and_then(|item| self.history.position(&item));
        }
        if newest.is_some() || merged {
            self.fix_selection();
            self.save();
        }
        Some((removed, newest))
    }

    /// Adds a phone's history entry, leaving the clipboard alone.
    fn merge(&mut self, entry: Entry) -> bool {
        let at = history::now().saturating_sub(entry.age);
        if self.deleted.covers(&entry.content.digest(), at) {
            return false;
        }
        let (text, image, png) = match entry.content {
            Content::Text(text) if !text.is_empty() && text.len() <= MAX_TEXT_UNITS => {
                (text.replace('\n', "\r\n"), None, None)
            }
            Content::Text(_) => return false,
            Content::Png(data) => match picture::describe(&data) {
                Some(image) => (String::new(), Some(image), Some(data)),
                None => return false,
            },
        };
        let item = Item {
            text,
            image,
            pinned: entry.pinned,
            pinned_at: 0,
            at,
        };
        let Some(dropped) = self.history.merge(item.clone()) else {
            return false;
        };
        self.discard(&dropped);
        // Store the picture only if it made it into the list.
        if let (Some(image), Some(data), Some(index)) = (image, png, self.history.position(&item)) {
            if self.images.save(image, &data).is_err() {
                self.history.remove(index);
                self.images.delete(image.id);
            }
        }
        true
    }

    /// Sends the whole history to the phones, and with `ask` requests theirs.
    fn send_all(&self, ask: bool) {
        let Some(sync) = &self.sync else {
            return;
        };
        let items = self.history.items().to_vec();
        let images = Store::new(self.path.with_file_name("images"));
        let images = std::sync::Arc::new(images);
        let now = history::now();
        let entries = items.into_iter().filter_map(move |item| {
            let content = Self::content_of(&images, &item)?;
            Some(Entry {
                pinned: item.pinned,
                age: now.saturating_sub(item.at),
                content,
            })
        });
        sync.send_all(entries, ask);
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
        // Before the caller discards the picture.
        if let Some(content) = Self::content_of(&self.images, &item) {
            let record = (content.digest(), history::now().max(item.at));
            self.deleted.add(record.0, record.1);
            self.save_deleted();
            self.share_deleted(&[record]);
            // Copying it again is news.
            self.synced = 0;
            self.share_pins();
        }
        let indices = self.history.indices(self.tab);
        self.selected = indices.get(position).or(indices.first()).copied();
        self.save();
        Some(item)
    }
}

/// Tells contents apart without keeping them.
fn fingerprint(content: &Content) -> u64 {
    match content {
        Content::Text(text) => picture::id(text.as_bytes()),
        Content::Png(data) => !picture::id(data),
    }
}

/// Listens for phones, if it is not already doing so.
fn start_sync(hwnd: HWND) {
    if with_app(|app| app.sync.is_some()) != Some(false) {
        return;
    }
    let window = hwnd as usize;
    let notify = move || unsafe {
        PostMessageW(window as HWND, WM_APP_SYNC, 0, 0);
    };
    with_app(|app| {
        app.sync = SyncServer::start(app.path.with_file_name("sync.json"), notify).ok();
        app.share_deleted(&[]);
        app.share_pins();
    });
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

        let was_visible = IsWindowVisible(hwnd) != 0;
        with_app(|app| {
            if foreground != hwnd {
                app.target = foreground;
            }
            // Opening is for the history, unless the shortcut needs attention.
            if !was_visible && matches!(app.tab, Tab::Sync | Tab::Help) && app.registered {
                app.select_tab(Tab::Recent);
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

fn register(hwnd: HWND, hotkey: Hotkey) -> bool {
    let modifiers = hotkey.modifiers | MOD_NOREPEAT;
    unsafe { RegisterHotKey(hwnd, HOTKEY_ID, modifiers, hotkey.key) != 0 }
}

/// Switches to a new shortcut, keeping the old one if Windows refuses it.
fn change_hotkey(hwnd: HWND, new: Hotkey) {
    let Some((old, was_registered)) = with_app(|app| (app.hotkey, app.registered)) else {
        return;
    };
    let mut problem = new.problem().map(|why| format!("{}: {why}", new.name()));
    let mut registered = was_registered;
    if problem.is_none() {
        unsafe { UnregisterHotKey(hwnd, HOTKEY_ID) };
        registered = register(hwnd, new);
        if !registered {
            let kept = if was_registered && register(hwnd, old) {
                registered = true;
                format!(" Still using {}.", old.name())
            } else {
                String::new()
            };
            problem = Some(format!(
                "Conflict: {} is used by another program or Windows.{kept}",
                new.name()
            ));
        }
    }
    with_app(|app| {
        app.recording = false;
        app.registered = registered;
        if problem.is_none() {
            app.hotkey = new;
            if new.save(&app.hotkey_path).is_err() {
                problem = Some("Changed, but it could not be saved.".into());
            }
        }
        app.problem = problem;
    });
    unsafe { InvalidateRect(hwnd, null(), 0) };
}

/// Takes a key press while waiting for a new shortcut.
fn record_key(hwnd: HWND, key: VIRTUAL_KEY) {
    let down = |key: VIRTUAL_KEY| unsafe { GetKeyState(key as i32) } < 0;
    // Wait for the key that goes with the modifiers.
    if matches!(key, VK_SHIFT | VK_CONTROL | VK_MENU | VK_LWIN | VK_RWIN) {
        return;
    }
    let mut modifiers = 0;
    for (held, bit) in [
        (down(VK_CONTROL), MOD_CONTROL),
        (down(VK_MENU), MOD_ALT),
        (down(VK_SHIFT), MOD_SHIFT),
        (down(VK_LWIN) || down(VK_RWIN), MOD_WIN),
    ] {
        if held {
            modifiers |= bit;
        }
    }
    if key == VK_ESCAPE && modifiers == 0 {
        with_app(|app| app.recording = false);
        unsafe { InvalidateRect(hwnd, null(), 0) };
        return;
    }
    change_hotkey(
        hwnd,
        Hotkey {
            modifiers,
            key: key as u32,
        },
    );
}

fn press(hwnd: HWND, button: Button) {
    match button {
        Button::Change => {
            // A conflict may have cleared since we last asked.
            let retry = with_app(|app| {
                app.focus = button;
                app.problem = None;
                app.recording = !app.recording;
                (!app.registered).then_some(app.hotkey)
            });
            if let Some(Some(hotkey)) = retry {
                let registered = register(hwnd, hotkey);
                with_app(|app| app.registered = registered);
            }
            unsafe { InvalidateRect(hwnd, null(), 0) };
        }
        Button::Hide => unsafe {
            ShowWindow(hwnd, SW_HIDE);
        },
        Button::Quit => unsafe {
            DestroyWindow(hwnd);
        },
    }
}

fn help_key(hwnd: HWND, key: VIRTUAL_KEY) {
    let step = match key {
        VK_UP => -1,
        VK_DOWN => 1,
        VK_RETURN => {
            if let Some(focus) = with_app(|app| app.focus) {
                press(hwnd, focus);
            }
            return;
        }
        _ => return,
    };
    with_app(|app| {
        let here = help::BUTTONS.iter().position(|&b| b == app.focus);
        let next = (here.unwrap_or(0) as isize + step).rem_euclid(3);
        app.focus = help::BUTTONS[next as usize];
    });
    unsafe { InvalidateRect(hwnd, null(), 0) };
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
    let tab = with_app(|app| app.tab);
    if !matches!(key, VK_ESCAPE | VK_LEFT | VK_RIGHT) {
        match tab {
            Some(Tab::Help) => return help_key(hwnd, key),
            Some(Tab::Sync) => return,
            _ => {}
        }
    }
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
            let right = key == VK_RIGHT;
            // Ctrl pins (right) or unpins (left) and follows the item.
            if ctrl && matches!(app.tab, Tab::Recent | Tab::Pinned) {
                if let Some(index) = app.selected {
                    app.pin(index, right);
                }
                app.select_tab(if right { Tab::Pinned } else { Tab::Recent });
            } else {
                app.select_tab(app.tab.step(if right { 1 } else { -1 }));
            }
        })),
        _ => return,
    }
    with_app(|app| app.scroll_to_selection(client.bottom));
    if with_app(|app| app.tab) == Some(Tab::Sync) {
        start_sync(hwnd);
    }
    unsafe { InvalidateRect(hwnd, null(), 0) };
}

fn unlink_devices(hwnd: HWND) {
    let sure = unsafe {
        MessageBoxW(
            hwnd,
            w!("Every paired phone will have to scan a new code. Unlink them all?"),
            w!("Clipboard Plus"),
            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
        )
    };
    if sure == IDYES {
        with_app(|app| app.sync.as_ref().map(SyncServer::unlink));
        unsafe { InvalidateRect(hwnd, null(), 0) };
    }
}

fn click(hwnd: HWND, x: i32, y: i32) {
    let mut client: RECT = unsafe { zeroed() };
    unsafe { GetClientRect(hwnd, &mut client) };
    let mut button = None;
    let mut unlink = false;
    let mut everything = false;
    let paste_item = with_app(|app| {
        if y >= app.scale(HEADER + TABS) {
            if app.tab == Tab::Sync {
                unlink = sync_tab::unlink_at(client, &|v| app.scale(v), x, y);
                let connected = app.sync.as_ref().is_some_and(|s| !s.devices().is_empty());
                everything = connected && sync_tab::sync_at(client, &|v| app.scale(v), x, y);
                return false;
            }
            if app.tab == Tab::Help {
                let top = app.scale(HEADER + TABS);
                button = help::button_at(client, top, &|v| app.scale(v), x, y);
                return false;
            }
            let index = app.row_at(y);
            app.selected = index.or(app.selected);
            return index.is_some();
        }
        let column = (x - app.scale(MARGIN)) / app.scale(TAB_WIDTH);
        if y >= app.scale(HEADER) && x >= app.scale(MARGIN) {
            if let Some(&tab) = Tab::ALL.get(column as usize) {
                app.select_tab(tab);
            }
        }
        false
    });
    if everything {
        with_app(|app| {
            app.send_all(true);
            app.sent_all = true;
        });
        unsafe { InvalidateRect(hwnd, null(), 0) };
    } else if unlink {
        unlink_devices(hwnd);
    } else if with_app(|app| app.tab) == Some(Tab::Sync) {
        start_sync(hwnd);
        unsafe { InvalidateRect(hwnd, null(), 0) };
    } else if let Some(button) = button {
        press(hwnd, button);
    } else if paste_item == Some(true) {
        paste(hwnd);
    } else {
        unsafe { InvalidateRect(hwnd, null(), 0) };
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
    canvas.text("Clipboard Plus", title, theme.ink, line);
    unsafe { SelectObject(dc, app.font) };

    // Tabs: a segmented control.
    let track = RECT {
        left: s(MARGIN),
        top: s(HEADER),
        right: s(MARGIN) + Tab::ALL.len() as i32 * s(TAB_WIDTH),
        bottom: s(HEADER + TABS - 10),
    };
    canvas.fill(track, s(9), theme.track);
    for (column, (tab, label)) in Tab::ALL
        .into_iter()
        .zip(["Recent", "Pinned", "Sync", "Help"])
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
        canvas.text(
            label,
            rect,
            if selected { theme.ink } else { theme.muted },
            line | DT_CENTER,
        );
    }
    canvas.fill(row(s(HEADER + TABS) - 1, 1), 0, theme.divider);

    let indices = app.history.indices(app.tab);
    let top = s(HEADER + TABS);
    if app.tab == Tab::Sync {
        let state = sync_tab::State {
            sent: app.sent_all,
            uri: app.sync.as_ref().map(SyncServer::pairing_uri),
            devices: app
                .sync
                .as_ref()
                .map(SyncServer::devices)
                .unwrap_or_default(),
        };
        let fonts = (app.font, app.title_font);
        sync_tab::draw(canvas, theme, fonts, client, top, &s, &state);
    } else if app.tab == Tab::Help {
        let state = help::State {
            hotkey: app.hotkey.name(),
            registered: app.registered,
            recording: app.recording,
            problem: app.problem.clone(),
            focus: app.focus,
        };
        let fonts = (app.font, app.title_font);
        help::draw(canvas, theme, fonts, client, top, &s, &state);
    } else if indices.is_empty() {
        let message = match app.tab {
            Tab::Recent => "Your copied text and images will appear here.",
            Tab::Pinned => "Press Ctrl+Right on a recent item to pin it.",
            Tab::Sync | Tab::Help => "",
        };
        canvas.text(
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
            canvas.text(&item.text, inset(rect), theme.ink, line | DT_END_ELLIPSIS);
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
        canvas.text(&size, label, theme.muted, line | DT_END_ELLIPSIS);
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
        WM_HOTKEY => {
            // Pressing the current shortcut while choosing one keeps it.
            if with_app(|app| std::mem::take(&mut app.recording)) == Some(true) {
                InvalidateRect(hwnd, null(), 0);
            } else {
                show(hwnd);
            }
        }
        WM_APP_SHOW => show(hwnd),
        WM_APP_SYNC => {
            if let Some(Some((removed, formats))) = with_app(App::receive) {
                for item in &removed {
                    clear_clipboard_if(hwnd, item);
                }
                if let Some(formats) = formats {
                    write_clipboard(hwnd, &formats);
                }
            }
            InvalidateRect(hwnd, null(), 0);
        }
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
        // Keys held with Alt arrive as "system" keys. Alt+F4 still quits.
        WM_KEYDOWN | WM_SYSKEYDOWN
            if with_app(|app| app.recording) == Some(true)
                && !(message == WM_SYSKEYDOWN && wparam as VIRTUAL_KEY == VK_F4) =>
        {
            record_key(hwnd, wparam as VIRTUAL_KEY)
        }
        WM_SYSCHAR if with_app(|app| app.recording) == Some(true) => {}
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
            // Help and Sync stay up, to be read or scanned while doing other things.
            let stay = with_app(|app| {
                app.recording = false;
                matches!(app.tab, Tab::Sync | Tab::Help)
            });
            if stay == Some(true) {
                InvalidateRect(hwnd, null(), 0);
            } else {
                ShowWindow(hwnd, SW_HIDE);
            }
        }
        // Coming back by mouse from a window we stayed above: paste there.
        WM_MOUSEACTIVATE => {
            let foreground = GetForegroundWindow();
            if foreground != hwnd {
                with_app(|app| app.target = foreground);
            }
            return MA_ACTIVATE as LRESULT;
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

        let background = std::env::args().any(|arg| arg == startup::BACKGROUND);
        // A second launch just opens the running instance.
        CreateMutexW(null(), 0, w!("ClipboardPlusSingleInstance"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let running = FindWindowW(CLASS_NAME, null());
            if !running.is_null() && !background {
                AllowSetForegroundWindow(ASFW_ANY);
                PostMessageW(running, WM_APP_SHOW, 0, 0);
            }
            return;
        }

        let path = history_path();
        let history = History::load(&path);
        let deleted = Deleted::load(&path.with_file_name("deleted.json"));
        startup::register();
        let images = Store::new(path.with_file_name("images"));
        let hotkey_path = path.with_file_name("hotkey.json");
        let hotkey = Hotkey::load(&hotkey_path);
        APP.with(|app| {
            *app.borrow_mut() = Some(App {
                history,
                path,
                images,
                deleted,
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
                hotkey,
                hotkey_path,
                registered: false,
                recording: false,
                problem: None,
                focus: Button::Change,
                sync: None,
                synced: 0,
                sent_all: false,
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
        let registered = register(hwnd, hotkey);
        with_app(|app| {
            app.registered = registered;
            // Open on the tab that explains the conflict and can fix it.
            if !registered {
                app.tab = Tab::Help;
            }
        });
        capture_clipboard(hwnd);
        if with_app(|app| app.path.with_file_name("sync.json").exists()) == Some(true) {
            start_sync(hwnd);
        }
        if !background {
            show(hwnd);
        }

        let mut message: MSG = zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}
