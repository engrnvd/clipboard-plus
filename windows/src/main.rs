#![windows_subsystem = "windows"]

mod canvas;
mod crypto;
mod deleted;
mod help;
mod history;
mod hotkey;
mod picture;
mod startup;
mod sync;
mod sync_tab;
mod theme;
mod ui;

fn main() {
    ui::run();
}
