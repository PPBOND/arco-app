//! Arco Mobile: a Makepad client for paired Arco hosts. Android and iOS load this library;
//! `main.rs` runs the same app on desktop for development.

pub use makepad_widgets;
pub use kit::messages::{MessagesRef, MessagesWidgetRefExt};

pub mod app;
mod images;
mod kit;
mod palette_dark;
mod palette_light;
mod platform;
mod render;
mod scan;
mod screens;
pub mod secrets;
mod state;
mod style;
mod text;
mod workbench;
