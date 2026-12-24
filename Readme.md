# Clipboard Plus

A lightweight clipboard history manager for Windows, written in Rust against the
plain Windows API. It idles at about 1 MB of private memory.

The earlier Electron version (Linux and macOS) is on the `electron` branch.

## Usage

The window is light or dark to match the Windows app mode.

Run `clipboard-plus.exe`. It records the text and images you copy while it is running.

| Key | Action |
|-----|--------|
| `Ctrl+Shift+V` | Open the history |
| `↑` / `↓` | Move through items |
| `←` / `→` | Switch between Recent, Pinned and Help |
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

## Building

On Windows, with [Rust](https://rustup.rs) and the Visual Studio C++ build tools:

```bash
cargo build --release
```

From Linux or WSL, with [llvm-mingw](https://github.com/mstorsjo/llvm-mingw) on `PATH`:

```bash
rustup target add x86_64-pc-windows-gnullvm
cargo build --release --target x86_64-pc-windows-gnullvm
```
