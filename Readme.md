# Clipboard Plus

Two apps that share a clipboard:

- **Clipboard Plus** (`windows/`): a lightweight clipboard history manager for
  Windows, written in Rust against the plain Windows API.
- **Keyboard Plus** (`android/`): a small Android keyboard with arrow keys, a
  number row, predictions, emoji and clipboard history.

The earlier Electron version (Linux and macOS) is on the `electron` branch.

## Usage

The window is light or dark to match the Windows app mode.

Run `clipboard-plus.exe`. It records the text and images you copy while it is running.

| Key | Action |
|-----|--------|
| `Ctrl+Shift+V` | Open the history |
| `↑` / `↓` | Move through items |
| `←` / `→` | Switch between Recent, Pinned, Sync and Help |
| `Ctrl+→` / `Ctrl+←` | Pin / unpin the selected item |
| `Enter` or click | Paste into the window you came from |
| `Delete` or `Backspace` | Remove the selected item |
| `Esc` | Hide the window |
| `Alt+F4` | Quit |

The Help tab lists these keys, has buttons to hide or quit, and changes the
shortcut that opens the window. It reports a conflict if Windows says the keys are
taken. Programs that intercept keys without registering them cannot be detected.
The window stays open on this tab when you click elsewhere.

- The 20 most recent items are kept, plus everything you pin.
- Text history is stored unencrypted in `%APPDATA%\ClipboardPlus\history.json`.
- Copies that ask not to be recorded (as password managers do) are skipped, as
  are texts over about a million characters and images over 40 megapixels.
- Images are saved as PNG files in `%APPDATA%\ClipboardPlus\images` and deleted
  when they leave the history. A copy offering both text and an image is kept as
  text. Image files copied in Explorer are not captured.
- Windows does not let a normal program paste into one running as
  administrator. The item is still on the clipboard, so press `Ctrl+V`.

## Syncing with a phone

1. Install `keyboard-plus.apk` and open Keyboard Plus. Turn the keyboard on and
   switch to it.
2. On the PC, open the Sync tab. If Windows Firewall asks, allow access on
   private networks.
3. In Keyboard Plus, choose **Scan the PC's code**.

Copies then appear on both devices. **Sync all entries** (on the Sync tab, in
Keyboard Plus, or in its clipboard panel) exchanges both histories on demand.
It adds missing entries and pins, keeps the 20 newest unpinned, and leaves the
clipboard alone. Deleting is not synced, so an entry deleted on one device comes
back if the other still has it. They go straight from one to the other,
encrypted, with no server, so both must be on the same network. The phone syncs
only while Keyboard Plus is the selected keyboard, because Android lets only the
keyboard read the clipboard in the background. Anyone who scans the code can
read what you copy; **Unlink all devices** makes a new one. The protocol is in
[docs/sync.md](docs/sync.md).

## Keyboard Plus

Languages: English, Urdu, Hindi, Spanish, Arabic, French, Bengali, Portuguese,
Russian and Indonesian. Swipe the space bar to switch, or hold it and drag to
move the cursor. Chinese is not included, as it needs a Pinyin engine.

## Building Clipboard Plus

Run these in `windows/`.

On Windows, with [Rust](https://rustup.rs) and the Visual Studio C++ build tools:

```bash
cargo build --release
```

From Linux or WSL, with [llvm-mingw](https://github.com/mstorsjo/llvm-mingw) on `PATH`:

```bash
rustup target add x86_64-pc-windows-gnullvm
cargo build --release --target x86_64-pc-windows-gnullvm
```

## Building Keyboard Plus

From WSL, using the Android SDK installed on Windows and a JDK 17:

```bash
./android/build.sh
```

The APK is written to `android/app/build/keyboard-plus.apk`. It is signed with
the debug key, for installing by hand. Third-party data and libraries are listed
in [android/THIRD_PARTY.md](android/THIRD_PARTY.md).
