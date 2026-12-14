// rust 1.96
// core：只放邏輯與資料，不引入任何視窗、WebView 或 UI 套件。
// 同一份 core 可以接 App 視窗、命令列或測試。

pub mod autostart;
pub mod config;
pub mod forwarder;
pub mod history;
pub mod unix_history;
pub mod hub;
pub mod i18n;
pub mod line_edit;
#[cfg(windows)]
pub mod login_session;
pub mod platform;
pub mod remote_auth;
pub mod state;
pub mod tailscale;
pub mod terminal;
#[cfg(windows)]
pub mod winlogon;
