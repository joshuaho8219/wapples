//! Everything that talks to Windows itself.

pub mod appbar;
pub mod apps;
pub mod autostart;
pub mod busy;
pub mod caption;
pub mod clock;
pub mod core;
pub mod desk;
pub mod desktop;
pub mod dnd;
pub mod drop;
pub mod explorer;
pub mod folder;
pub mod jumplist;
pub mod menus;
pub mod picture;
pub mod power;
pub mod preview;
pub mod reg;
pub mod services;
pub mod shell;
pub mod status;
pub mod taskband;
pub mod taskbar;
pub mod tray;
pub mod wall;
pub mod win;
pub mod win_e;
pub mod work;

/// Undo what does not depend on anything remembered: the Win+E key and Explorer's own icons.
/// Harmless when there is nothing to undo.
pub fn put_back() {
    win_e::release();
    desktop::show_icons();
}
