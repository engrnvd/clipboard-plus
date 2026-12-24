# Clipboard Plus

A lightweight clipboard history manager for Windows, written in Rust against the
plain Windows API. It idles at about 1 MB of private memory.

The earlier Electron version (Linux and macOS) is on the `electron` branch.

## Usage

Run `clipboard-plus.exe`. It records the text you copy while it is running.

| Key | Action |
|-----|--------|
| `Ctrl+Shift+V` | Open the history |
| `↑` / `↓` | Move through items |
| `←` / `→` | Switch between Recent and Pinned |
| `Ctrl+→` / `Ctrl+←` | Pin / unpin the selected item |
| `Enter` or click | Paste into the window you came from |
| `Delete` | Remove the selected item |
| `Esc` | Hide the window |
| `Alt+F4` | Quit |

- The 20 most recent items are kept, plus everything you pin.
- History is stored unencrypted in `%APPDATA%\ClipboardPlus\history.json`.
- Copies that ask not to be recorded (as password managers do) are skipped, as
  are copies over about a million characters.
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
