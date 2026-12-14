// rust 1.96 + local-ip-address 0.6 + qrcode 0.15
// 手機配對：列出這台電腦可以被手機連到的位址，並把位址做成 QR Code。
// 優先順序：Tailscale、實體區網、虛擬網卡（VirtualBox、WSL 等，通常手機連不到）。

use std::net::{IpAddr, Ipv4Addr};

use qrcode::QrCode;
use qrcode::render::svg;
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Address {
	/// "tailscale"、"lan" 或 "virtual"，前端依這個顯示標籤
	pub kind: String,
	/// 網卡名稱，方便使用者認出是哪一張
	pub adapter: String,
	/// 手機掃描後要連的網址，已帶 token
	pub url: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
	Tailscale,
	Lan,
	Virtual,
}

impl Kind {
	fn label(self) -> &'static str {
		match self {
			Kind::Tailscale => "tailscale",
			Kind::Lan => "lan",
			Kind::Virtual => "virtual",
		}
	}
}

fn is_virtual_adapter(name: &str) -> bool {
	let lower: String = name.to_lowercase();
	let markers: [&str; 8] = [
		"virtual",
		"vmware",
		"vethernet",
		"host-only",
		"docker",
		"wsl",
		"hyper-v",
		"vbox",
	];
	for marker in markers {
		if lower.contains(marker) {
			return true;
		}
	}
	false
}

/// 判斷一個位址是哪一類。手機不可能連到的位址（本機、連結本地、公開位址）回傳 None。
fn classify(ip: Ipv4Addr, adapter: &str) -> Option<Kind> {
	if ip.is_loopback() || ip.is_link_local() || ip.is_unspecified() {
		return None;
	}
	if ip.octets()[0] == 100 && (ip.octets()[1] & 0xc0) == 64 {
		return Some(Kind::Tailscale);
	}
	if !ip.is_private() {
		return None;
	}
	if is_virtual_adapter(adapter) {
		return Some(Kind::Virtual);
	}
	Some(Kind::Lan)
}

/// 從網卡清單整理出配對位址，依優先順序排好。
pub fn build_addresses(interfaces: &[(String, IpAddr)], port: u16, token: &str) -> Vec<Address> {
	let mut found: Vec<(Kind, Address)> = Vec::new();
	for (adapter, ip) in interfaces {
		let IpAddr::V4(v4) = ip else {
			continue;
		};
		let Some(kind) = classify(*v4, adapter) else {
			continue;
		};
		found.push((
			kind,
			Address {
				kind: kind.label().to_string(),
				adapter: adapter.clone(),
				url: format!("http://{v4}:{port}/?token={token}"),
			},
		));
	}
	found.sort_by_key(|(kind, _)| *kind);
	found.into_iter().map(|(_, address)| address).collect()
}

/// 讀這台電腦目前的網卡，整理出配對位址。
pub fn addresses(port: u16, token: &str) -> Vec<Address> {
	match local_ip_address::list_afinet_netifas() {
		Ok(interfaces) => build_addresses(&interfaces, port, token),
		Err(_) => Vec::new(),
	}
}

/// 把文字做成 QR Code 的 SVG（黑底白格的相反：白底黑格，掃描器才讀得到）。
pub fn qr_svg(text: &str) -> Result<String, String> {
	let code = QrCode::new(text.as_bytes()).map_err(|error| error.to_string())?;
	Ok(code.render::<svg::Color>().min_dimensions(240, 240).build())
}

#[cfg(test)]
mod tests {
	use super::*;

	fn ip(text: &str) -> IpAddr {
		text.parse().unwrap()
	}

	#[test]
	fn classify_by_range_and_adapter() {
		let tailscale: Ipv4Addr = "100.101.1.2".parse().unwrap();
		assert_eq!(classify(tailscale, "Tailscale"), Some(Kind::Tailscale));
		let lan: Ipv4Addr = "192.168.1.5".parse().unwrap();
		assert_eq!(classify(lan, "Wi-Fi"), Some(Kind::Lan));
		assert_eq!(
			classify(lan, "VirtualBox Host-Only Network"),
			Some(Kind::Virtual)
		);
		assert_eq!(classify("127.0.0.1".parse().unwrap(), "lo"), None);
		assert_eq!(classify("169.254.3.3".parse().unwrap(), "Ethernet"), None);
		assert_eq!(classify("8.8.8.8".parse().unwrap(), "Ethernet"), None);
	}

	#[test]
	fn addresses_are_sorted_tailscale_then_lan_then_virtual() {
		let interfaces = vec![
			(
				"VirtualBox Host-Only Network".to_string(),
				ip("192.168.56.1"),
			),
			("Wi-Fi".to_string(), ip("192.168.1.8")),
			("Tailscale".to_string(), ip("100.64.0.9")),
			("Loopback".to_string(), ip("127.0.0.1")),
			("Wi-Fi".to_string(), ip("fe80::1")),
		];
		let found = build_addresses(&interfaces, 7777, "tok");
		assert_eq!(found.len(), 3);
		assert_eq!(found[0].kind, "tailscale");
		assert_eq!(found[1].kind, "lan");
		assert_eq!(found[2].kind, "virtual");
		assert_eq!(found[1].url, "http://192.168.1.8:7777/?token=tok");
	}

	#[test]
	fn qr_is_svg() {
		let svg_text = qr_svg("http://192.168.1.8:7777/?token=abc").unwrap();
		assert!(svg_text.contains("<svg"));
	}
}
