//! The assistant: Qwen, running on this computer.
//!
//! The models run in a program of their own, llama.cpp's server, which only this computer can reach and which
//! ends with us. It and the models are fetched when the user asks for them, and nothing that is said, written
//! or answered ever leaves the computer.

pub mod brain;
pub mod deeds;
pub mod engine;
pub mod eyes;
pub mod fetch;
pub mod reading;
pub mod setup;
pub mod store;
pub mod voice;
pub mod wake;
