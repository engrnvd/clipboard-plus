//! The Help tab: the shortcut that opens the window, a list of keys, and the
//! buttons to hide or quit.

use crate::canvas::Canvas;
use crate::theme::Theme;
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Button {
    Change,
    Hide,
    Quit,
}

pub const BUTTONS: [Button; 3] = [Button::Change, Button::Hide, Button::Quit];

/// What the tab shows.
pub struct State {
    pub hotkey: String,
    /// Whether Windows has given us the shortcut.
    pub registered: bool,
    pub recording: bool,
    /// Why the last change did not happen.
    pub problem: Option<String>,
    /// The button that Enter presses.
    pub focus: Button,
}

const KEYS: [(&str, &str); 7] = [
    ("Up / Down", "Move through items"),
    ("Left / Right", "Switch tabs"),
    ("Enter or click", "Paste the item"),
    ("Ctrl + Right", "Pin the item"),
    ("Ctrl + Left", "Unpin the item"),
    ("Delete / Backspace", "Remove the item"),
    ("Esc", "Hide this window"),
];

struct Layout {
    card: RECT,
    change: RECT,
    keys_top: i32,
    hide: RECT,
    quit: RECT,
}

fn rect(left: i32, top: i32, width: i32, height: i32) -> RECT {
    RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

/// `top` is where the tab's content starts; `s` scales from 96 DPI.
fn layout(client: RECT, top: i32, s: &dyn Fn(i32) -> i32) -> Layout {
    let (margin, width) = (s(16), client.right - s(32));
    let card = rect(margin, top + s(36), width, s(116));
    let change = rect(card.right - s(108), card.top + s(14), s(94), s(32));
    let half = (width - s(10)) / 2;
    let bottom = client.bottom - s(52);
    Layout {
        card,
        change,
        keys_top: card.bottom + s(18),
        hide: rect(margin, bottom, half, s(36)),
        quit: rect(margin + half + s(10), bottom, half, s(36)),
    }
}

pub fn button_at(client: RECT, top: i32, s: &dyn Fn(i32) -> i32, x: i32, y: i32) -> Option<Button> {
    let layout = layout(client, top, s);
    let rects = [layout.change, layout.hide, layout.quit];
    BUTTONS
        .into_iter()
        .zip(rects)
        .find(|(_, r)| (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y))
        .map(|(button, _)| button)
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
    let layout = layout(client, top, s);
    let line = DT_SINGLELINE | DT_VCENTER;
    let left = s(20);
    let wide = |y: i32, height: i32| rect(left, y, client.right - 2 * left, height);
    let select = |font: HFONT| unsafe {
        SelectObject(dc, font);
    };

    select(bold);
    canvas.text("Shortcut to open", wide(top + s(8), s(24)), theme.ink, line);

    let card = layout.card;
    canvas.fill(card, s(10), theme.track);
    let inside = rect(
        card.left + s(14),
        card.top + s(14),
        card.right - card.left - s(130),
        s(32),
    );
    let shown = if state.recording {
        "Press new keys…"
    } else {
        &state.hotkey
    };
    canvas.text(shown, inside, theme.ink, line);

    select(font);
    let (message, color) = if state.recording {
        (
            "Esc cancels. If nothing happens, another program is using those keys.".to_string(),
            theme.muted,
        )
    } else if let Some(problem) = &state.problem {
        (problem.clone(), theme.warning)
    } else if state.registered {
        ("Active. No conflict found.".to_string(), theme.accent)
    } else {
        (
            format!("Conflict: another program is using {}.", state.hotkey),
            theme.warning,
        )
    };
    let status = rect(
        inside.left,
        card.top + s(58),
        card.right - card.left - s(28),
        s(48),
    );
    canvas.text(&message, status, color, DT_WORDBREAK);

    let mut button = |which: Button, area: RECT, label: &str| {
        let focused = state.focus == which;
        if focused {
            let ring = rect(
                area.left - s(2),
                area.top - s(2),
                area.right - area.left + s(4),
                area.bottom - area.top + s(4),
            );
            canvas.fill(ring, s(10), theme.accent);
        }
        let inner = if which == Button::Change {
            theme.pill
        } else {
            theme.track
        };
        canvas.fill(area, s(8), inner);
        let ink = if which == Button::Quit {
            theme.warning
        } else {
            theme.ink
        };
        canvas.text(label, area, ink, line | DT_CENTER);
    };
    let change = if state.recording { "Cancel" } else { "Change" };
    button(Button::Change, layout.change, change);
    button(Button::Hide, layout.hide, "Hide window");
    button(Button::Quit, layout.quit, "Quit app");

    select(bold);
    canvas.text("Keys", wide(layout.keys_top, s(24)), theme.ink, line);
    select(font);
    for (n, (keys, action)) in KEYS.iter().enumerate() {
        let row = wide(layout.keys_top + s(30) + n as i32 * s(28), s(28));
        // Small screens: stop before running into the buttons.
        if row.bottom > layout.hide.top - s(6) {
            break;
        }
        canvas.text(keys, row, theme.muted, line);
        let action_area = RECT {
            left: row.left + s(170),
            ..row
        };
        canvas.text(action, action_area, theme.ink, line);
    }
}
