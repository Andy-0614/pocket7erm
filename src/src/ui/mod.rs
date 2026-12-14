// rust 1.96 + tauri 2
// ui：只負責顯示與輸入。視窗呼叫的指令與系統匣都在這裡，邏輯一律交給 core。

pub mod commands;
pub mod remote;
pub mod tray;
