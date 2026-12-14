// rust 1.96 + axum 0.8 + tokio 1.54
// 網頁終端機：每個使用者的端口就是那個使用者的終端機（只綁 127.0.0.1）。
// 轉發器把 8080 轉到選中的使用者，所以瀏覽器開 http://127.0.0.1:8080/?token=... 就是他的 shell。
// 防護：token（常數時間比對）、Host 必須是本機名稱（擋 DNS rebinding）、有 Origin 就必須與 Host 相同（擋跨站與 WebSocket 劫持）。

use std::io;

use axum::Router;
use axum::extract::ws::{Message, WebSocket};
use axum::extract::{Query, State, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use serde::Deserialize;
use tokio::net::TcpListener;
use tracing::info;

use crate::platform;
use crate::terminal::{self, Session};

const PAGE: &str = include_str!("assets/web-terminal/terminal.html");
const XTERM_JS: &str = include_str!("../web/vendor/xterm.js");
const XTERM_CSS: &str = include_str!("../web/vendor/xterm.css");
const EXTRAS_JS: &str = include_str!("../web/term_extras.js");
const FIT_JS: &str = include_str!("../web/vendor/addon-fit.js");

#[derive(Clone)]
pub struct WebTerminal {
	/// 這個端口服務的使用者
	pub user: String,
	pub token: String,
	/// 瀏覽器可能用來連進來的本機端口：自己的端口與轉發端口
	pub allowed_ports: Vec<u16>,
	pub shell: String,
	/// 允許手機等其他裝置（Host 是區網或 Tailscale 位址）
	pub allow_remote: bool,
}

/// 只綁本機。要讓別台裝置看到，請用 Tailscale 等工具另外代理。
pub async fn bind(port: u16) -> io::Result<TcpListener> {
	TcpListener::bind(("127.0.0.1", port)).await
}

pub async fn serve(listener: TcpListener, context: WebTerminal) -> io::Result<()> {
	axum::serve(listener, router(context)).await
}

pub fn router(context: WebTerminal) -> Router {
	Router::new()
		.route("/", get(page))
		.route("/ws", get(socket))
		.route(
			"/term_extras.js",
			get(|| async { asset("text/javascript", EXTRAS_JS) }),
		)
		.route(
			"/vendor/xterm.js",
			get(|| async { asset("text/javascript", XTERM_JS) }),
		)
		.route(
			"/vendor/xterm.css",
			get(|| async { asset("text/css", XTERM_CSS) }),
		)
		.route(
			"/vendor/addon-fit.js",
			get(|| async { asset("text/javascript", FIT_JS) }),
		)
		.with_state(context)
}

fn asset(kind: &'static str, body: &'static str) -> Response {
	(
		[
			(header::CONTENT_TYPE, kind),
			(header::CACHE_CONTROL, "no-store"),
		],
		body,
	)
		.into_response()
}

#[derive(Deserialize)]
struct TokenQuery {
	token: Option<String>,
	/// 瀏覽器一開始的欄列數，shell 啟動時就用這個大小（PSReadLine 等會在啟動時檢查）
	cols: Option<u16>,
	rows: Option<u16>,
}

/// 常數時間比對，不讓人用回應時間猜 token。
fn token_matches(expected: &str, given: &str) -> bool {
	let a = expected.as_bytes();
	let b = given.as_bytes();
	let mut diff: usize = a.len() ^ b.len();
	for (index, byte) in a.iter().enumerate() {
		let other: u8 = b.get(index).copied().unwrap_or(0);
		diff |= usize::from(byte ^ other);
	}
	!expected.is_empty() && diff == 0
}

/// Host 必須是「本機名稱或位址 + 已知端口」。擋 DNS rebinding：別人的網域指到本機也過不了。
/// allow_remote 時，區網（私有網段）與 Tailscale（100.64.0.0/10）位址也算。
fn host_ok(host: &str, ports: &[u16], allow_remote: bool) -> bool {
	let Some((name, port_text)) = host.rsplit_once(':') else {
		return false;
	};
	let Ok(port) = port_text.parse::<u16>() else {
		return false;
	};
	if !ports.contains(&port) {
		return false;
	}
	if name == "localhost" {
		return true;
	}
	let Ok(ip) = name.parse::<std::net::Ipv4Addr>() else {
		return false;
	};
	if ip.is_loopback() {
		return true;
	}
	let is_tailscale: bool = ip.octets()[0] == 100 && (ip.octets()[1] & 0xc0) == 64;
	allow_remote && (ip.is_private() || is_tailscale)
}

/// 檢查 Host、Origin 與 token。通過回傳 None，否則回傳要給的錯誤回應。
fn check(context: &WebTerminal, headers: &HeaderMap, token: Option<&str>) -> Option<Response> {
	let host: &str = headers
		.get(header::HOST)
		.and_then(|value| value.to_str().ok())
		.unwrap_or("");
	if !host_ok(host, &context.allowed_ports, context.allow_remote) {
		return Some((StatusCode::FORBIDDEN, "bad host").into_response());
	}
	if let Some(origin) = headers
		.get(header::ORIGIN)
		.and_then(|value| value.to_str().ok())
	{
		let expected_http: String = format!("http://{host}");
		if origin != expected_http {
			return Some((StatusCode::FORBIDDEN, "bad origin").into_response());
		}
	}
	if !token_matches(&context.token, token.unwrap_or("")) {
		return Some((StatusCode::FORBIDDEN, "missing or wrong token").into_response());
	}
	None
}

async fn page(
	State(context): State<WebTerminal>,
	headers: HeaderMap,
	Query(query): Query<TokenQuery>,
) -> Response {
	if let Some(rejected) = check(&context, &headers, query.token.as_deref()) {
		return rejected;
	}
	Html(PAGE).into_response()
}

async fn socket(
	State(context): State<WebTerminal>,
	headers: HeaderMap,
	Query(query): Query<TokenQuery>,
	upgrade: WebSocketUpgrade,
) -> Response {
	if let Some(rejected) = check(&context, &headers, query.token.as_deref()) {
		return rejected;
	}
	let size: (u16, u16) = (
		query.cols.unwrap_or(80).clamp(1, 500),
		query.rows.unwrap_or(24).clamp(1, 500),
	);
	upgrade
		.max_message_size(64 * 1024)
		.on_upgrade(move |socket| run(socket, context, size))
}

/// 前端傳來的訊息：t = "i" 是輸入（d），t = "r" 是調整大小（c 欄、r 列）。
#[derive(Deserialize)]
struct ClientMessage {
	t: String,
	d: Option<String>,
	c: Option<u16>,
	r: Option<u16>,
}

async fn run(mut socket: WebSocket, context: WebTerminal, size: (u16, u16)) {
	let user: String = context.user.clone();
	let shell: String = terminal::pick_shell(&context.shell);
	let launch = terminal::launch_for(&shell, &user, &platform::current_user(), cfg!(windows));
	let (mut session, mut output) = match Session::spawn(&launch, size.0, size.1) {
		Ok(pair) => pair,
		Err(error) => {
			let _ = socket
				.send(Message::Text(format!("\r\n{shell}: {error}\r\n").into()))
				.await;
			return;
		}
	};
	info!("web terminal started for {user}");
	loop {
		tokio::select! {
			chunk = output.recv() => match chunk {
				Some(bytes) => {
					if socket.send(Message::Binary(bytes.into())).await.is_err() {
						break;
					}
				}
				None => break,
			},
			incoming = socket.recv() => match incoming {
				Some(Ok(Message::Text(text))) => handle_message(&mut session, text.as_str()),
				Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
				Some(Ok(_)) => {}
			},
		}
	}
	info!("web terminal ended");
}

fn handle_message(session: &mut Session, text: &str) {
	let Ok(message) = serde_json::from_str::<ClientMessage>(text) else {
		return;
	};
	if message.t == "i" {
		if let Some(data) = message.d {
			let _ = session.write_input(data.as_bytes());
		}
	} else if message.t == "r" {
		let cols: u16 = message.c.unwrap_or(80).clamp(1, 500);
		let rows: u16 = message.r.unwrap_or(24).clamp(1, 500);
		let _ = session.resize(cols, rows);
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn token_compare() {
		assert!(token_matches("abc123", "abc123"));
		assert!(!token_matches("abc123", "abc124"));
		assert!(!token_matches("abc123", "abc12"));
		assert!(!token_matches("abc123", ""));
		assert!(!token_matches("", ""));
	}

	#[test]
	fn host_must_be_known_name_with_port() {
		let ports = [3000, 8080];
		assert!(host_ok("127.0.0.1:3000", &ports, false));
		assert!(host_ok("localhost:8080", &ports, false));
		assert!(!host_ok("evil.example:8080", &ports, false));
		assert!(!host_ok("127.0.0.1:8000", &ports, false));
		assert!(!host_ok("127.0.0.1", &ports, false));
	}

	#[test]
	fn lan_and_tailscale_hosts_need_allow_remote() {
		let ports = [8080];
		assert!(!host_ok("192.168.1.5:8080", &ports, false));
		assert!(host_ok("192.168.1.5:8080", &ports, true));
		assert!(host_ok("100.101.1.2:8080", &ports, true));
		assert!(!host_ok("8.8.8.8:8080", &ports, true));
	}
}
