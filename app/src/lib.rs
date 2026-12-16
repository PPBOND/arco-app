//! Arco Mobile: a Makepad client for paired Arco hosts. Android and iOS load this library;
//! `main.rs` runs the same app on desktop for development.

pub use makepad_widgets;

pub mod app;
mod kit;
mod render;
mod screens;
pub mod secrets;
mod state;
mod style;
