#![windows_subsystem = "windows"]

mod canvas;
mod help;
mod history;
mod hotkey;
mod picture;
mod theme;
mod ui;

fn main() {
    ui::run();
}
