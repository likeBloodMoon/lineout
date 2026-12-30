//! Everything in Lineout that does not need Windows: the audio model, the flyout layout and
//! input handling, config and hotkey parsing. It builds and tests on any platform, which is
//! how most of the app's behaviour gets covered without a sound card.

#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod backend;
pub mod cli;
pub mod config;
pub mod demo;
pub mod eq;
pub mod hotkey;
pub mod model;
pub mod names;
pub mod placement;
pub mod routing;
pub mod theme;
pub mod ui;

pub use backend::{AudioBackend, BackendError, FakeBackend};
pub use model::{App, Device, Flow, Snapshot};
