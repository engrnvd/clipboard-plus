//! Light and dark colours, chosen by the Windows "app mode" setting.

use crate::canvas::rgb;
use windows_sys::{
    core::w,
    Win32::{Foundation::COLORREF, System::Registry::*},
};

/// The green of both apps' icons, the only accent in either mode.
const GREEN: COLORREF = rgb(22, 163, 74);

pub struct Theme {
    pub background: COLORREF,
    pub accent: COLORREF,
    /// Text on the accent.
    pub on_accent: COLORREF,
    pub highlight: COLORREF,
    pub track: COLORREF,
    /// A raised button.
    pub pill: COLORREF,
    pub line: COLORREF,
    pub divider: COLORREF,
    pub border: COLORREF,
    pub ink: COLORREF,
    pub muted: COLORREF,
    pub warning: COLORREF,
}

pub static LIGHT: Theme = Theme {
    background: rgb(255, 255, 255),
    accent: GREEN,
    on_accent: rgb(255, 255, 255),
    highlight: rgb(232, 247, 238),
    track: rgb(241, 241, 244),
    pill: rgb(255, 255, 255),
    line: rgb(228, 228, 231),
    divider: rgb(241, 241, 244),
    border: rgb(212, 212, 216),
    ink: rgb(24, 24, 27),
    muted: rgb(113, 113, 122),
    warning: rgb(185, 28, 28),
};

pub static DARK: Theme = Theme {
    background: rgb(24, 24, 27),
    accent: GREEN,
    on_accent: rgb(255, 255, 255),
    highlight: rgb(29, 55, 42),
    track: rgb(39, 39, 42),
    pill: rgb(63, 63, 70),
    line: rgb(63, 63, 70),
    divider: rgb(39, 39, 42),
    border: rgb(63, 63, 70),
    ink: rgb(244, 244, 245),
    muted: rgb(161, 161, 170),
    warning: rgb(248, 113, 113),
};

/// Light unless Windows says otherwise.
pub fn current() -> &'static Theme {
    let mut light: u32 = 1;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: the buffer is a u32 and `size` says so.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut light).cast(),
            &mut size,
        );
    }
    if light == 0 {
        &DARK
    } else {
        &LIGHT
    }
}
