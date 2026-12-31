//! Arco Mobile: a Makepad client for paired Arco hosts. Android and iOS load this library;
//! `main.rs` runs the same app on desktop for development.

pub use makepad_widgets;
pub use kit::messages::{MessagesRef, MessagesWidgetRefExt};

pub mod app;
#[cfg(debug_assertions)]
mod demo;
mod diagnostics;
mod diagrams;
mod images;
mod kit;
mod notices;
mod palette_dark;
mod palette_light;
mod plan_limits;
mod platform;
mod prefs;
mod render;
mod scan;
mod screens;
pub mod secrets;
mod services;
mod state;
mod style;
mod text;
mod text_scale;
mod workbench;
