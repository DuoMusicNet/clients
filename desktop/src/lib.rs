//! Cliente de escritorio de DuoMusic para servidores con el contrato HTTP v1.
pub mod api;
pub mod app;
pub mod art;
pub mod audio;
pub mod connect;
pub mod directory;
pub mod directory_login;
#[cfg(feature = "e2e")]
pub mod e2e;
pub mod lyrics;
#[cfg(target_os = "macos")]
pub mod macos_window;
pub mod media_keys;
pub mod model;
pub mod queue;
pub mod store;
pub mod ui;
