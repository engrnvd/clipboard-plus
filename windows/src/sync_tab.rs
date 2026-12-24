//! The Sync tab: the QR code a phone scans, who is connected, and unlinking.

use crate::canvas::{rgb, Canvas};
use crate::theme::Theme;
use qrcodegen::{QrCode, QrCodeEcc};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*};

/// What the tab shows.
pub struct State {
    /// None when listening could not be started.
    pub uri: Option<String>,
    pub devices: Vec<String>,
    /// Whether everything has been sent since the tab was opened.
    pub sent: bool,
}

fn sync_area(client: RECT, s: &dyn Fn(i32) -> i32) -> RECT {
    let below = unlink_area(client, s);
    RECT {
        top: below.top - s(44),
        bottom: below.bottom - s(44),
        ..below
    }
}

fn inside(area: RECT, x: i32, y: i32) -> bool {
    (area.left..area.right).contains(&x) && (area.top..area.bottom).contains(&y)
}

pub fn sync_at(client: RECT, s: &dyn Fn(i32) -> i32, x: i32, y: i32) -> bool {
    inside(sync_area(client, s), x, y)
}

fn unlink_area(client: RECT, s: &dyn Fn(i32) -> i32) -> RECT {
    RECT {
        left: s(16),
        top: client.bottom - s(52),
        right: client.right - s(16),
        bottom: client.bottom - s(16),
    }
}

pub fn unlink_at(client: RECT, s: &dyn Fn(i32) -> i32, x: i32, y: i32) -> bool {
    inside(unlink_area(client, s), x, y)
}

fn draw_code(canvas: &mut Canvas, uri: &str, area: RECT) {
    let Ok(code) = QrCode::encode_text(uri, QrCodeEcc::Medium) else {
        return;
    };
    // Always dark on white, with a quiet border, so cameras can read it.
    canvas.fill(area, 8, rgb(255, 255, 255));
    let modules = code.size() + 6;
    let size = (area.right - area.left) / modules;
    let start = (area.right - area.left - size * code.size()) / 2;
    for y in 0..code.size() {
        for x in 0..code.size() {
            if code.get_module(x, y) {
                let left = area.left + start + x * size;
                let top = area.top + start + y * size;
                let module = RECT {
                    left,
                    top,
                    right: left + size,
                    bottom: top + size,
                };
                canvas.fill(module, 0, rgb(0, 0, 0));
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw(
    canvas: &mut Canvas,
    theme: &Theme,
    fonts: (HFONT, HFONT),
    client: RECT,
    top: i32,
    s: &dyn Fn(i32) -> i32,
    state: &State,
) {
    let (font, bold) = fonts;
    let dc = canvas.dc;
    let select = |font: HFONT| unsafe {
        SelectObject(dc, font);
    };
    let wide = |y: i32, height: i32| RECT {
        left: s(20),
        top: y,
        right: client.right - s(20),
        bottom: y + height,
    };
    let center = DT_CENTER | DT_WORDBREAK;

    select(bold);
    canvas.text(
        "Scan with Keyboard Plus",
        wide(top + s(8), s(24)),
        theme.ink,
        DT_CENTER,
    );
    select(font);

    let side = s(300).min(client.bottom - top - s(244)).max(s(120));
    let code = RECT {
        left: (client.right - side) / 2,
        top: top + s(40),
        right: (client.right + side) / 2,
        bottom: top + s(40) + side,
    };
    let below = code.bottom + s(12);
    let Some(uri) = &state.uri else {
        canvas.text(
            "Sync could not start: this PC would not open a network port.",
            wide(code.top, s(48)),
            theme.warning,
            center,
        );
        return;
    };
    draw_code(canvas, uri, code);

    let (status, color) = if state.devices.is_empty() {
        ("Waiting for a phone…".to_string(), theme.muted)
    } else {
        (
            format!("Connected: {}", state.devices.join(", ")),
            theme.accent,
        )
    };
    canvas.text(
        &status,
        wide(below, s(22)),
        color,
        DT_CENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
    canvas.text(
        "Both devices must be on the same network. If Windows asks, allow access on private networks. Anyone who scans this code can see what you copy.",
        wide(below + s(28), s(64)),
        theme.muted,
        center,
    );

    let button = sync_area(client, s);
    canvas.fill(button, s(8), theme.track);
    canvas.text(
        if state.sent {
            "Sync started ✓"
        } else {
            "Sync all entries"
        },
        button,
        if state.devices.is_empty() {
            theme.muted
        } else {
            theme.accent
        },
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );

    let button = unlink_area(client, s);
    canvas.fill(button, s(8), theme.track);
    canvas.text(
        "Unlink all devices",
        button,
        theme.warning,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );
}
