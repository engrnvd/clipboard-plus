# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

Clipboard Plus is a Windows-only clipboard history manager in Rust, opened with `Ctrl+Shift+V` by default.
Low memory use is the priority: plain Win32 and GDI, no webview, GUI toolkit or async runtime.
The old Electron app is on the `electron` branch.

## Commands

From WSL, with `~/.cargo/bin` and `~/.local/llvm-mingw/bin` on `PATH`:

```bash
cargo build --release --target x86_64-pc-windows-gnullvm
cargo clippy --all-targets --target x86_64-pc-windows-gnullvm
# Test binaries are Windows .exe files and run through WSL interop.
CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_RUNNER=env cargo test --target x86_64-pc-windows-gnullvm
```

## Architecture

- `src/picture.rs`: copied images as PNG plus a raw thumbnail on disk, so none are held in memory. Unit tested.
- `src/history.rs`: items `{ text, image, pinned }`, newest first, unpinned capped at 20, JSON persistence. No Windows calls; unit tested.
- `src/help.rs`: layout, drawing and hit testing of the Help tab.
- `src/hotkey.rs`: the configurable open shortcut, its limits and persistence. Unit tested.
- `src/theme.rs`: light and dark palettes, chosen from the Windows app mode.
- `src/canvas.rs`: GDI back buffer with smooth rounded rectangles.
- `src/ui.rs`: window, painting, global hotkey, clipboard listener, paste (`SendInput` Ctrl+V into the previously focused window), single instance.
- State lives in a thread-local `RefCell`. Do not call anything that sends a window message while inside `with_app`.
