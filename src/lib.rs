//! Wapples: a liquid-glass desktop for Windows.

pub mod anim;
pub mod event;
pub mod geom;
pub mod logic;
pub mod settings;

#[cfg(windows)]
#[macro_use]
pub mod log;
#[cfg(windows)]
pub mod ai;
#[cfg(windows)]
pub mod app;
#[cfg(windows)]
pub mod apps;
#[cfg(windows)]
pub mod cli;
#[cfg(windows)]
pub mod ctx;
#[cfg(windows)]
pub mod finder;
#[cfg(windows)]
pub mod gfx;
#[cfg(windows)]
pub mod shots;
#[cfg(windows)]
pub mod sys;
#[cfg(windows)]
pub mod ui;
