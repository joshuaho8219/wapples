//! Everything that talks to Windows itself.

pub mod appbar;
pub mod apps;
pub mod autostart;
pub mod busy;
pub mod caption;
pub mod clip;
pub mod clock;
pub mod core;
pub mod desk;
pub mod desktop;
pub mod dialogs;
pub mod dnd;
pub mod drop;
pub mod explorer;
pub mod film;
pub mod folder;
pub mod hotkeys;
pub mod jumplist;
pub mod late;
pub mod mediakeys;
pub mod menus;
pub mod ocr;
pub mod pc;
pub mod pdf;
pub mod picture;
pub mod pods;
pub mod power;
pub mod preview;
pub mod record;
pub mod reg;
pub mod services;
pub mod share;
pub mod shell;
pub mod shoot;
pub mod status;
pub mod taskband;
pub mod taskbar;
pub mod tasks;
pub mod terminal;
pub mod tray;
pub mod trouble;
pub mod wall;
pub mod win;
pub mod win_e;
pub mod work;

/// Undo what does not depend on anything remembered: the Win+E key and Explorer's own icons.
/// Harmless when there is nothing to undo.
pub fn put_back() {
    win_e::release();
    desktop::show_icons();
    terminal::set(false);
    pods::put_back();
}
