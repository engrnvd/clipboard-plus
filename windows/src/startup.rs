//! Starting with Windows, through the user's Run key. Turning it off in Task
//! Manager's Startup apps is remembered separately, so registering again at each
//! launch keeps the path current without overruling that.

use windows_sys::{
    core::w,
    Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ},
};

/// Given when Windows starts the app, which then stays out of sight.
pub const BACKGROUND: &str = "--background";

pub fn register() {
    // A development build must not take the installed app's place.
    if cfg!(debug_assertions) {
        return;
    }
    let Ok(path) = std::env::current_exe() else {
        return;
    };
    let command: Vec<u16> = format!("\"{}\" {BACKGROUND}", path.display())
        .encode_utf16()
        .chain([0])
        .collect();
    // SAFETY: the data is a terminated string of the length given, in bytes.
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Run"),
            w!("Clipboard Plus"),
            REG_SZ,
            command.as_ptr().cast(),
            (command.len() * 2) as u32,
        );
    }
}
