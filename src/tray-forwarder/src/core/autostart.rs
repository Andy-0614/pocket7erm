// rust 1.96 + auto-launch 0.6
// 開機自動啟動：Windows 寫登錄檔，macOS 與 Linux 寫對應的啟動項目。

use std::env;

use auto_launch::{AutoLaunch, AutoLaunchBuilder};

const APP_NAME: &str = "tray-forwarder";

fn build() -> Result<AutoLaunch, String> {
	let exe = env::current_exe().map_err(|error| error.to_string())?;
	let path: &str = exe
		.to_str()
		.ok_or_else(|| "執行檔路徑不是有效的文字".to_string())?;
	AutoLaunchBuilder::new()
		.set_app_name(APP_NAME)
		.set_app_path(path)
		// 開機啟動時不要彈出視窗，只放在系統匣
		.set_args(&["--hidden"])
		.build()
		.map_err(|error| error.to_string())
}

/// 目前是否已設成開機啟動。查不到就當作沒開。
pub fn is_enabled() -> bool {
	match build() {
		Ok(launcher) => launcher.is_enabled().unwrap_or(false),
		Err(_) => false,
	}
}

/// 開或關開機啟動。
pub fn set_enabled(enabled: bool) -> Result<(), String> {
	let launcher = build()?;
	if enabled {
		launcher.enable().map_err(|error| error.to_string())
	} else {
		launcher.disable().map_err(|error| error.to_string())
	}
}
