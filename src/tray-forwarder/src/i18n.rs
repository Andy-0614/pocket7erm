// rust 1.96 + sys-locale 0.3
// 多語系：繁體中文與英文。系統匣選單與使用者看得到的錯誤都從這裡取文字。
// 網頁前端有自己的字典（web/app.js），語系規則相同。

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
	ZhTw,
	En,
}

impl Lang {
	/// 依設定檔的 language 決定語系。"zh-tw" 與 "en" 直接指定，其他（含 "auto"）看系統語系。
	pub fn resolve(setting: &str) -> Lang {
		match setting.trim().to_ascii_lowercase().as_str() {
			"zh-tw" | "zh" | "zh-hant" => Lang::ZhTw,
			"en" | "en-us" | "en-gb" => Lang::En,
			_ => {
				let locale: String = sys_locale::get_locale().unwrap_or_default();
				Lang::from_locale(&locale)
			}
		}
	}

	/// 系統語系以 zh 開頭就用繁體中文，其他一律英文。
	pub fn from_locale(locale: &str) -> Lang {
		if locale.to_ascii_lowercase().starts_with("zh") {
			Lang::ZhTw
		} else {
			Lang::En
		}
	}

	pub fn menu_toggle(self) -> &'static str {
		match self {
			Lang::ZhTw => "轉發",
			Lang::En => "Forwarding",
		}
	}

	pub fn menu_users(self) -> &'static str {
		match self {
			Lang::ZhTw => "使用者",
			Lang::En => "Users",
		}
	}

	pub fn menu_open_web(self) -> &'static str {
		match self {
			Lang::ZhTw => "開啟網頁控制台",
			Lang::En => "Open web console",
		}
	}

	pub fn menu_show_qr(self) -> &'static str {
		match self {
			Lang::ZhTw => "顯示 QR Code（手機連線）",
			Lang::En => "Show QR code (phone)",
		}
	}

	pub fn menu_show_lan_qr(self) -> &'static str {
		match self {
			Lang::ZhTw => "顯示 QR Code（同一個 Wi-Fi）",
			Lang::En => "Show QR code (same Wi-Fi)",
		}
	}

	pub fn menu_autostart(self) -> &'static str {
		match self {
			Lang::ZhTw => "開機自動啟動",
			Lang::En => "Start at login",
		}
	}

	pub fn menu_quit(self) -> &'static str {
		match self {
			Lang::ZhTw => "結束",
			Lang::En => "Quit",
		}
	}

	pub fn tooltip_on(self, user: &str, port: u16) -> String {
		match self {
			Lang::ZhTw => format!("轉發開啟：{user} → 127.0.0.1:{port}"),
			Lang::En => format!("Forwarding on: {user} → 127.0.0.1:{port}"),
		}
	}

	pub fn tooltip_off(self, user: &str) -> String {
		match self {
			Lang::ZhTw => format!("轉發關閉（目前使用者：{user}）"),
			Lang::En => format!("Forwarding off (user: {user})"),
		}
	}

	pub fn tooltip_error(self, message: &str) -> String {
		match self {
			Lang::ZhTw => format!("錯誤：{message}"),
			Lang::En => format!("Error: {message}"),
		}
	}

	pub fn err_config(self, detail: &str) -> String {
		match self {
			Lang::ZhTw => format!("設定檔有問題：{detail}"),
			Lang::En => format!("Config problem: {detail}"),
		}
	}

	pub fn err_forward_port(self, port: u16, detail: &str) -> String {
		match self {
			Lang::ZhTw => format!("轉發端口 {port} 開不了：{detail}"),
			Lang::En => format!("Cannot open forwarding port {port}: {detail}"),
		}
	}

	pub fn err_control_port(self, port: u16, detail: &str) -> String {
		match self {
			Lang::ZhTw => format!("控制台端口 {port} 開不了：{detail}"),
			Lang::En => format!("Cannot open console port {port}: {detail}"),
		}
	}

	pub fn err_web_stopped(self, detail: &str) -> String {
		match self {
			Lang::ZhTw => format!("網頁伺服器停了：{detail}"),
			Lang::En => format!("Web server stopped: {detail}"),
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn explicit_setting_wins() {
		assert_eq!(Lang::resolve("zh-tw"), Lang::ZhTw);
		assert_eq!(Lang::resolve("ZH-TW"), Lang::ZhTw);
		assert_eq!(Lang::resolve(" EN "), Lang::En);
	}

	#[test]
	fn locale_zh_variants_are_chinese() {
		assert_eq!(Lang::from_locale("zh-TW"), Lang::ZhTw);
		assert_eq!(Lang::from_locale("zh_Hant_TW"), Lang::ZhTw);
	}

	#[test]
	fn other_locales_fall_back_to_english() {
		assert_eq!(Lang::from_locale("ja-JP"), Lang::En);
		assert_eq!(Lang::from_locale(""), Lang::En);
	}

	#[test]
	fn both_languages_have_text_for_every_menu_item() {
		for lang in [Lang::ZhTw, Lang::En] {
			assert!(!lang.menu_toggle().is_empty());
			assert!(!lang.menu_users().is_empty());
			assert!(!lang.menu_open_web().is_empty());
			assert!(!lang.menu_show_qr().is_empty());
			assert!(!lang.menu_show_lan_qr().is_empty());
			assert!(!lang.menu_autostart().is_empty());
			assert!(!lang.menu_quit().is_empty());
		}
	}

	#[test]
	fn tooltips_contain_the_values() {
		assert!(Lang::En.tooltip_on("alice", 3001).contains("3001"));
		assert!(Lang::ZhTw.tooltip_off("bob").contains("bob"));
	}
}
