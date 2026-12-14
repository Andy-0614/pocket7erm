// rust 1.96 + tauri 2
// 進入點。Windows 的 release 版不顯示黑色 console 視窗。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
	tray_forwarder_lib::run();
}
