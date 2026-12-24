//! The configurable shortcut that opens the window: its name, its limits and
//! where it is saved.

use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Hotkey {
    /// `MOD_CONTROL`, `MOD_ALT`, `MOD_SHIFT` and `MOD_WIN` bits.
    pub modifiers: u32,
    /// A virtual key code.
    pub key: u32,
}

impl Default for Hotkey {
    fn default() -> Hotkey {
        Hotkey {
            modifiers: MOD_CONTROL | MOD_SHIFT,
            key: VK_V as u32,
        }
    }
}

impl Hotkey {
    /// Why this combination must not be used, if it must not. Windows would
    /// accept these, and then they would stop working everywhere else.
    pub fn problem(self) -> Option<&'static str> {
        let function_key = (VK_F1 as u32..=VK_F24 as u32).contains(&self.key);
        if self.modifiers & (MOD_CONTROL | MOD_ALT | MOD_WIN) == 0 && !function_key {
            return Some("Include Ctrl, Alt or Win, or use a function key.");
        }
        // Ctrl+V is also what pasting sends.
        if self.modifiers == MOD_CONTROL && b"ACVXZYS".contains(&(self.key as u8)) && self.key < 128
        {
            return Some("Other programs need that for editing.");
        }
        None
    }

    pub fn name(self) -> String {
        let mut name = String::new();
        for (bit, label) in [
            (MOD_CONTROL, "Ctrl"),
            (MOD_ALT, "Alt"),
            (MOD_SHIFT, "Shift"),
            (MOD_WIN, "Win"),
        ] {
            if self.modifiers & bit != 0 {
                name.push_str(label);
                name.push('+');
            }
        }
        name + &key_name(self.key)
    }

    /// The default if nothing usable has been saved.
    pub fn load(path: &Path) -> Hotkey {
        fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Hotkey>(&bytes).ok())
            .filter(|hotkey| hotkey.problem().is_none())
            .unwrap_or_default()
    }

    pub fn save(self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(path, serde_json::to_vec(&self)?)
    }
}

fn key_name(key: u32) -> String {
    let fixed = match key as u16 {
        VK_SPACE => "Space",
        VK_RETURN => "Enter",
        VK_TAB => "Tab",
        VK_BACK => "Backspace",
        VK_DELETE => "Delete",
        VK_INSERT => "Insert",
        VK_HOME => "Home",
        VK_END => "End",
        VK_PRIOR => "Page Up",
        VK_NEXT => "Page Down",
        VK_UP => "Up",
        VK_DOWN => "Down",
        VK_LEFT => "Left",
        VK_RIGHT => "Right",
        VK_PAUSE => "Pause",
        _ => "",
    };
    if !fixed.is_empty() {
        return fixed.into();
    }
    if (VK_F1 as u32..=VK_F24 as u32).contains(&key) {
        return format!("F{}", key - VK_F1 as u32 + 1);
    }
    if (VK_NUMPAD0 as u32..=VK_NUMPAD9 as u32).contains(&key) {
        return format!("Num {}", key - VK_NUMPAD0 as u32);
    }
    // Letters, digits and punctuation, as the keyboard layout labels them.
    let character = unsafe { MapVirtualKeyW(key, MAPVK_VK_TO_CHAR) } & 0x7fff;
    match char::from_u32(character) {
        Some(c) if !c.is_control() && c != ' ' => c.to_uppercase().collect(),
        _ => format!("Key {key}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hotkey(modifiers: u32, key: u16) -> Hotkey {
        Hotkey {
            modifiers,
            key: key as u32,
        }
    }

    #[test]
    fn names() {
        assert_eq!(Hotkey::default().name(), "Ctrl+Shift+V");
        assert_eq!(hotkey(MOD_ALT | MOD_WIN, VK_F5).name(), "Alt+Win+F5");
        assert_eq!(hotkey(MOD_CONTROL, VK_SPACE).name(), "Ctrl+Space");
    }

    #[test]
    fn refuses_keys_that_would_break_typing_or_editing() {
        assert!(hotkey(0, VK_V).problem().is_some());
        assert!(hotkey(MOD_SHIFT, VK_V).problem().is_some());
        assert!(hotkey(MOD_CONTROL, VK_V).problem().is_some());
        assert!(hotkey(MOD_CONTROL, VK_F5).problem().is_none());
        assert!(hotkey(0, VK_F9).problem().is_none());
        assert!(hotkey(MOD_ALT, VK_V).problem().is_none());
    }

    #[test]
    fn falls_back_to_the_default() {
        let path = std::env::temp_dir().join(format!("cbp-key-{}.json", std::process::id()));
        assert_eq!(Hotkey::load(&path), Hotkey::default());
        hotkey(MOD_ALT, VK_C).save(&path).unwrap();
        assert_eq!(Hotkey::load(&path), hotkey(MOD_ALT, VK_C));
        hotkey(MOD_CONTROL, VK_V).save(&path).unwrap();
        assert_eq!(Hotkey::load(&path), Hotkey::default());
        fs::remove_file(path).unwrap();
    }
}
