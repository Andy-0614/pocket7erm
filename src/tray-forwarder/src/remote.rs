// rust 1.96 + axum 0.8 + tokio 1.54
// 遠端 API：給手機 App 連的 REST、SSE 即時同步與 WebSocket 終端機。沒有任何網頁畫面。
// 只在設定 allow_lan 後才會啟動，綁 0.0.0.0；區網與 Tailscale 裝置用 token 驗證。
// 仍保留 Tailscale-User-Login 標頭的判斷，給經過 tailscale serve 代理的本機連線用。

use std::convert::Infallible;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;

use axum::extract::ws::{Message, WebSocket};
use axum::extract::{ConnectInfo, Request, State, WebSocketUpgrade};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::stream::{Stream, unfold};
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;
use tracing::{info, warn};

use crate::state::{SharedState, Snapshot};
use crate::terminal::{self, Session};

/// 遠端 API 用得到的設定。
pub struct WebSettings {
	pub allowed_logins: Vec<String>,
	pub terminal_enabled: bool,
	pub shell: String,
	pub allow_lan: bool,
	pub lan_token: String,
}

#[derive(Clone)]
pub struct WebContext {
	pub state: SharedState,
	pub settings: Arc<WebSettings>,
}

/// 回給前端的完整畫面資料。
#[derive(Serialize)]
struct StateView {
	#[serde(flatten)]
	snapshot: Snapshot,
	terminal_enabled: bool,
}

#[derive(Deserialize)]
struct EnabledBody {
	enabled: bool,
}

#[derive(Deserialize)]
struct UserBody {
	name: String,
}

/// 預設只綁本機。lan 為 true 時綁所有網卡，讓同一個網路的手機也能連。
pub async fn bind(port: u16, lan: bool) -> io::Result<TcpListener> {
	let host: &str = if lan { "0.0.0.0" } else { "127.0.0.1" };
	TcpListener::bind((host, port)).await
}

pub async fn serve(listener: TcpListener, context: WebContext) -> io::Result<()> {
	// 要知道對方的 IP，guard 才分得出是本機、區網還是別的地方
	let app = router(context).into_make_service_with_connect_info::<SocketAddr>();
	axum::serve(listener, app).await
}

pub fn router(context: WebContext) -> Router {
	Router::new()
		.route("/api/state", get(get_state))
		.route("/api/enabled", post(set_enabled))
		.route("/api/user", post(set_user))
		.route("/api/events", get(events))
		.route("/api/terminal", get(terminal_socket))
		.layer(middleware::from_fn_with_state(context.clone(), guard))
		.with_state(context)
}

// ---------- 身分與來源檢查 ----------

/// 每個請求都先過這關，依「對方從哪裡連進來」分兩條路：
///
/// 來自本機（loopback，包含 tailscale serve 的代理）：
/// 1. 帶 Tailscale-User-Login 的，帳號必須在白名單（白名單是空的就全部拒絕）。
/// 2. 沒帶的，只有 Host 是本機位址才放行。tailscale funnel 進來的請求沒有這個標頭，
///    但 Host 是公開網域，會在這裡被擋掉。同時也擋掉 DNS rebinding。
///
/// 來自其他位址（只有 allow_lan 開啟時才連得到）：
/// 1. 對方 IP 必須是私有網段，Host 必須是私有 IP 或區網主機名稱。
/// 2. 一律忽略 Tailscale-User-Login 標頭，因為區網裝置可以隨便偽造。
/// 3. 必須帶正確的 token（網址 ?token= 或 cookie）。網址帶對時順便種 cookie，之後不用再帶。
///
/// 兩條路都要：有 Origin 的，必須與 Host 相同，擋掉別的網站對本機發的跨站請求與 WebSocket 劫持。
async fn guard(State(context): State<WebContext>, request: Request, next: Next) -> Response {
	let headers: &HeaderMap = request.headers();
	let host: String = header_text(headers, "host").to_ascii_lowercase();
	let login: String = header_text(headers, "tailscale-user-login");
	let origin: String = header_text(headers, "origin").to_ascii_lowercase();
	let peer: Option<IpAddr> = peer_ip(&request);
	// 沒有連線資訊（單元測試）時當作本機
	let from_loopback: bool = match peer {
		Some(ip) => ip.to_canonical().is_loopback(),
		None => true,
	};
	let mut set_cookie: Option<String> = None;

	if from_loopback {
		if !login.is_empty() {
			let mut allowed: bool = false;
			for candidate in &context.settings.allowed_logins {
				if candidate.eq_ignore_ascii_case(&login) {
					allowed = true;
				}
			}
			if !allowed {
				warn!("rejected {login}: not in allowed_logins");
				return (StatusCode::FORBIDDEN, "forbidden: account not allowed").into_response();
			}
		} else if !is_local_host(&host) {
			warn!("rejected request without Tailscale identity and non-local Host: {host}");
			return (StatusCode::FORBIDDEN, "forbidden: no identity").into_response();
		}
	} else {
		let peer_is_private: bool = match peer {
			Some(ip) => is_private_ip(ip),
			None => false,
		};
		if !context.settings.allow_lan || !peer_is_private || !is_lan_host(&host) {
			warn!("rejected LAN request: peer {peer:?}, Host {host}");
			return (StatusCode::FORBIDDEN, "forbidden: not a LAN request").into_response();
		}
		match token_from_request(&request) {
			Some((token, from_query)) if token_matches(&context.settings.lan_token, &token) => {
				if from_query {
					set_cookie = Some(format!(
						"{COOKIE_NAME}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age=31536000"
					));
				}
			}
			_ => {
				warn!("rejected LAN request from {peer:?}: missing or wrong token");
				return (StatusCode::FORBIDDEN, "forbidden: token required").into_response();
			}
		}
	}

	if !origin.is_empty() {
		let origin_host: &str = origin
			.strip_prefix("https://")
			.or_else(|| origin.strip_prefix("http://"))
			.unwrap_or("");
		if origin_host != host {
			warn!("rejected cross-site request: Origin {origin} differs from Host {host}");
			return (StatusCode::FORBIDDEN, "forbidden: origin mismatch").into_response();
		}
	}

	let mut response: Response = next.run(request).await;
	if let Some(cookie) = set_cookie
		&& let Ok(value) = HeaderValue::from_str(&cookie)
	{
		response.headers_mut().insert(header::SET_COOKIE, value);
	}
	response
}

const COOKIE_NAME: &str = "tf_token";

fn peer_ip(request: &Request) -> Option<IpAddr> {
	request
		.extensions()
		.get::<ConnectInfo<SocketAddr>>()
		.map(|info| info.0.ip())
}

/// 私有網段、Tailscale（100.64.0.0/10）、本機、連結本地（IPv4）；唯一本地位址與連結本地（IPv6）。
fn is_private_ip(ip: IpAddr) -> bool {
	match ip.to_canonical() {
		IpAddr::V4(v4) => {
			// 100.64.0.0/10 是 Tailscale 給每台裝置的位址
			let is_tailscale: bool = v4.octets()[0] == 100 && (v4.octets()[1] & 0xc0) == 64;
			v4.is_private() || v4.is_link_local() || v4.is_loopback() || is_tailscale
		}
		IpAddr::V6(v6) => {
			let first: u16 = v6.segments()[0];
			v6.is_loopback() || (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80
		}
	}
}

/// Host 去掉端口。IPv6 的 [::1]:80 也能處理。
fn host_name(host: &str) -> &str {
	match host.rsplit_once(':') {
		Some((before, after)) if !after.contains(']') => before,
		_ => host,
	}
}

/// 區網裡會出現的 Host：私有 IP，或單一標籤、.local、.lan、.home.arpa 的主機名稱。
/// 公開網域（含 DNS rebinding 的壞網域）一律不是。
fn is_lan_host(host: &str) -> bool {
	let name: &str = host_name(host);
	if let Ok(ip) = name.parse::<Ipv4Addr>() {
		return is_private_ip(IpAddr::V4(ip));
	}
	if let Some(inner) = name
		.strip_prefix('[')
		.and_then(|rest| rest.strip_suffix(']'))
	{
		return match inner.parse::<Ipv6Addr>() {
			Ok(ip) => is_private_ip(IpAddr::V6(ip)),
			Err(_) => false,
		};
	}
	if name.is_empty() {
		return false;
	}
	!name.contains('.')
		|| name.ends_with(".local")
		|| name.ends_with(".lan")
		|| name.ends_with(".home.arpa")
}

/// 取出請求帶的 token：網址的 ?token= 優先，其次 cookie。回傳 (token, 是否來自網址)。
fn token_from_request(request: &Request) -> Option<(String, bool)> {
	if let Some(query) = request.uri().query() {
		for pair in query.split('&') {
			if let Some(value) = pair.strip_prefix("token=") {
				return Some((value.to_string(), true));
			}
		}
	}
	let cookies: String = header_text(request.headers(), "cookie");
	for part in cookies.split(';') {
		if let Some(value) = part.trim().strip_prefix("tf_token=") {
			return Some((value.to_string(), false));
		}
	}
	None
}

/// 固定時間比較，不會因為前幾個字元對了就提早結束而洩漏資訊。
fn token_matches(expected: &str, supplied: &str) -> bool {
	let left: &[u8] = expected.as_bytes();
	let right: &[u8] = supplied.as_bytes();
	if left.is_empty() || left.len() != right.len() {
		return false;
	}
	let mut difference: u8 = 0;
	for index in 0..left.len() {
		difference |= left[index] ^ right[index];
	}
	difference == 0
}

fn header_text(headers: &HeaderMap, name: &str) -> String {
	match headers.get(name) {
		Some(value) => value.to_str().unwrap_or("").trim().to_string(),
		None => String::new(),
	}
}

fn is_local_host(host: &str) -> bool {
	let name: &str = host_name(host);
	name == "127.0.0.1" || name == "localhost" || name == "[::1]"
}

// ---------- API ----------

fn view_of(context: &WebContext) -> StateView {
	StateView {
		snapshot: context.state.snapshot(),
		terminal_enabled: context.settings.terminal_enabled,
	}
}

async fn get_state(State(context): State<WebContext>) -> Json<StateView> {
	Json(view_of(&context))
}

async fn set_enabled(
	State(context): State<WebContext>,
	Json(body): Json<EnabledBody>,
) -> Json<StateView> {
	context.state.set_enabled(body.enabled);
	Json(view_of(&context))
}

async fn set_user(State(context): State<WebContext>, Json(body): Json<UserBody>) -> Response {
	match context.state.select_user(&body.name) {
		Ok(_) => Json(view_of(&context)).into_response(),
		Err(error) => (StatusCode::BAD_REQUEST, error.to_string()).into_response(),
	}
}

/// SSE：一連上就送目前狀態，之後每次狀態改變再送一次。
async fn events(
	State(context): State<WebContext>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
	let receiver = context.state.subscribe();
	let terminal_enabled: bool = context.settings.terminal_enabled;
	let stream = unfold((receiver, true), move |(mut receiver, first)| async move {
		if !first && receiver.changed().await.is_err() {
			return None;
		}
		let view = StateView {
			snapshot: receiver.borrow_and_update().clone(),
			terminal_enabled,
		};
		let data: String = serde_json::to_string(&view).unwrap_or_default();
		let event: Result<Event, Infallible> = Ok(Event::default().data(data));
		Some((event, (receiver, false)))
	});
	Sse::new(stream).keep_alive(KeepAlive::default())
}

// ---------- 終端機 WebSocket ----------

/// 前端傳來的訊息：t = "i" 是輸入（d），t = "r" 是調整大小（c 欄、r 列）。
#[derive(Deserialize)]
struct ClientMessage {
	t: String,
	d: Option<String>,
	c: Option<u16>,
	r: Option<u16>,
}

async fn terminal_socket(State(context): State<WebContext>, upgrade: WebSocketUpgrade) -> Response {
	if !context.settings.terminal_enabled {
		return (StatusCode::NOT_FOUND, "terminal is disabled").into_response();
	}
	let shell: String = terminal::pick_shell(&context.settings.shell);
	upgrade.on_upgrade(move |socket| run_terminal(socket, shell))
}

async fn run_terminal(mut socket: WebSocket, shell: String) {
	let (mut session, mut output) = match Session::spawn(&shell, 80, 24) {
		Ok(pair) => pair,
		Err(error) => {
			let detail: String = format!("{shell}: {error}");
			let text: String =
				serde_json::json!({ "t": "error", "code": "shell_failed", "detail": detail })
					.to_string();
			let _ = socket.send(Message::Text(text.into())).await;
			return;
		}
	};
	info!("terminal started: {shell}");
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
				Some(Ok(Message::Text(text))) => handle_client_message(&mut session, text.as_str()),
				Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
				Some(Ok(_)) => {}
			},
		}
	}
	info!("terminal ended");
}

fn handle_client_message(session: &mut Session, text: &str) {
	let message: ClientMessage = match serde_json::from_str(text) {
		Ok(message) => message,
		Err(_) => return,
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

// ---------- QR Code 與靜態檔 ----------

#[cfg(test)]
mod tests {
	use super::*;
	use crate::state::{AppState, UserEntry};
	use axum::body::Body;
	use axum::http::Request as HttpRequest;
	use tower::ServiceExt;

	fn context(terminal_enabled: bool, allowed: &[&str]) -> WebContext {
		let users = vec![
			UserEntry {
				name: "alice".to_string(),
				target_port: 3001,
			},
			UserEntry {
				name: "bob".to_string(),
				target_port: 3002,
			},
		];
		let settings = WebSettings {
			allowed_logins: allowed.iter().map(|login| login.to_string()).collect(),
			terminal_enabled,
			shell: String::new(),
			allow_lan: false,
			lan_token: String::new(),
		};
		WebContext {
			state: AppState::new(users, "alice").unwrap(),
			settings: Arc::new(settings),
		}
	}

	const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef";

	fn lan_context(allow_lan: bool) -> WebContext {
		let mut base = context(false, &["me@example.com"]);
		let settings = WebSettings {
			allowed_logins: vec!["me@example.com".to_string()],
			terminal_enabled: false,
			shell: String::new(),
			allow_lan,
			lan_token: TOKEN.to_string(),
		};
		base.settings = Arc::new(settings);
		base
	}

	fn from_peer(mut request: HttpRequest<Body>, ip: &str) -> HttpRequest<Body> {
		let address: SocketAddr = format!("{ip}:50000").parse().unwrap();
		request.extensions_mut().insert(ConnectInfo(address));
		request
	}

	async fn status_of(context: WebContext, request: HttpRequest<Body>) -> StatusCode {
		router(context).oneshot(request).await.unwrap().status()
	}

	fn get_request(uri: &str, headers: &[(&str, &str)]) -> HttpRequest<Body> {
		let mut builder = HttpRequest::builder().uri(uri);
		for (name, value) in headers {
			builder = builder.header(*name, *value);
		}
		builder.body(Body::empty()).unwrap()
	}

	fn post_request(uri: &str, headers: &[(&str, &str)], body: &str) -> HttpRequest<Body> {
		let mut builder = HttpRequest::builder()
			.method("POST")
			.uri(uri)
			.header("content-type", "application/json");
		for (name, value) in headers {
			builder = builder.header(*name, *value);
		}
		builder.body(Body::from(body.to_string())).unwrap()
	}

	#[tokio::test]
	async fn local_host_without_login_is_allowed() {
		let request = get_request("/api/state", &[("host", "127.0.0.1:7777")]);
		assert_eq!(
			status_of(context(false, &[]), request).await,
			StatusCode::OK
		);
	}

	#[tokio::test]
	async fn public_host_without_login_is_rejected() {
		let request = get_request("/api/state", &[("host", "pc.example.ts.net")]);
		assert_eq!(
			status_of(context(false, &["me@example.com"]), request).await,
			StatusCode::FORBIDDEN
		);
	}

	#[tokio::test]
	async fn listed_login_is_allowed() {
		let headers = [
			("host", "pc.example.ts.net"),
			("tailscale-user-login", "Me@Example.com"),
		];
		let request = get_request("/api/state", &headers);
		assert_eq!(
			status_of(context(false, &["me@example.com"]), request).await,
			StatusCode::OK
		);
	}

	#[tokio::test]
	async fn unlisted_login_is_rejected() {
		let headers = [
			("host", "pc.example.ts.net"),
			("tailscale-user-login", "eve@example.com"),
		];
		let request = get_request("/api/state", &headers);
		assert_eq!(
			status_of(context(false, &["me@example.com"]), request).await,
			StatusCode::FORBIDDEN
		);
	}

	#[tokio::test]
	async fn empty_allow_list_rejects_every_login() {
		let headers = [
			("host", "pc.example.ts.net"),
			("tailscale-user-login", "me@example.com"),
		];
		let request = get_request("/api/state", &headers);
		assert_eq!(
			status_of(context(false, &[]), request).await,
			StatusCode::FORBIDDEN
		);
	}

	#[tokio::test]
	async fn cross_site_post_is_rejected_and_state_unchanged() {
		let ctx = context(false, &[]);
		let headers = [
			("host", "127.0.0.1:7777"),
			("origin", "https://evil.example"),
		];
		let request = post_request("/api/enabled", &headers, r#"{"enabled":true}"#);
		assert_eq!(status_of(ctx.clone(), request).await, StatusCode::FORBIDDEN);
		assert!(!ctx.state.snapshot().enabled);
	}

	#[tokio::test]
	async fn same_origin_post_changes_state() {
		let ctx = context(false, &[]);
		let headers = [
			("host", "127.0.0.1:7777"),
			("origin", "http://127.0.0.1:7777"),
		];
		let request = post_request("/api/enabled", &headers, r#"{"enabled":true}"#);
		assert_eq!(status_of(ctx.clone(), request).await, StatusCode::OK);
		assert!(ctx.state.snapshot().enabled);
	}

	#[tokio::test]
	async fn unknown_user_is_bad_request() {
		let ctx = context(false, &[]);
		let request = post_request(
			"/api/user",
			&[("host", "localhost:7777")],
			r#"{"name":"mallory"}"#,
		);
		assert_eq!(
			status_of(ctx.clone(), request).await,
			StatusCode::BAD_REQUEST
		);
		assert_eq!(ctx.state.snapshot().current_user, "alice");
	}

	#[tokio::test]
	async fn known_user_is_selected() {
		let ctx = context(false, &[]);
		let request = post_request(
			"/api/user",
			&[("host", "localhost:7777")],
			r#"{"name":"bob"}"#,
		);
		assert_eq!(status_of(ctx.clone(), request).await, StatusCode::OK);
		assert_eq!(ctx.state.snapshot().current_user, "bob");
	}

	#[tokio::test]
	async fn lan_peer_with_token_in_url_is_allowed_and_gets_cookie() {
		let uri = format!("/api/state?token={TOKEN}");
		let request = from_peer(
			get_request(&uri, &[("host", "192.168.1.5:7777")]),
			"192.168.1.20",
		);
		let response = router(lan_context(true)).oneshot(request).await.unwrap();
		assert_eq!(response.status(), StatusCode::OK);
		let cookie = response
			.headers()
			.get("set-cookie")
			.unwrap()
			.to_str()
			.unwrap()
			.to_string();
		assert!(cookie.contains(&format!("tf_token={TOKEN}")));
		assert!(cookie.contains("HttpOnly"));
		assert!(cookie.contains("SameSite=Strict"));
	}

	#[tokio::test]
	async fn lan_peer_with_cookie_is_allowed_without_new_cookie() {
		let cookie = format!("theme=dark; tf_token={TOKEN}");
		let headers = [("host", "192.168.1.5:7777"), ("cookie", cookie.as_str())];
		let request = from_peer(get_request("/api/state", &headers), "192.168.1.20");
		let response = router(lan_context(true)).oneshot(request).await.unwrap();
		assert_eq!(response.status(), StatusCode::OK);
		assert!(response.headers().get("set-cookie").is_none());
	}

	#[tokio::test]
	async fn lan_peer_without_or_with_wrong_token_is_rejected() {
		let plain = from_peer(
			get_request("/api/state", &[("host", "192.168.1.5:7777")]),
			"192.168.1.20",
		);
		assert_eq!(
			status_of(lan_context(true), plain).await,
			StatusCode::FORBIDDEN
		);
		let wrong = from_peer(
			get_request(
				"/api/state?token=0000000000000000",
				&[("host", "192.168.1.5:7777")],
			),
			"192.168.1.20",
		);
		assert_eq!(
			status_of(lan_context(true), wrong).await,
			StatusCode::FORBIDDEN
		);
	}

	#[tokio::test]
	async fn lan_peer_cannot_use_forged_tailscale_header() {
		let headers = [
			("host", "192.168.1.5:7777"),
			("tailscale-user-login", "me@example.com"),
		];
		let request = from_peer(get_request("/api/state", &headers), "192.168.1.20");
		assert_eq!(
			status_of(lan_context(true), request).await,
			StatusCode::FORBIDDEN
		);
	}

	#[tokio::test]
	async fn lan_peer_cannot_fake_local_host() {
		let request = from_peer(
			get_request("/api/state", &[("host", "127.0.0.1:7777")]),
			"192.168.1.20",
		);
		assert_eq!(
			status_of(lan_context(true), request).await,
			StatusCode::FORBIDDEN
		);
	}

	#[tokio::test]
	async fn lan_peer_with_public_host_is_rejected_even_with_token() {
		let uri = format!("/api/state?token={TOKEN}");
		let request = from_peer(
			get_request(&uri, &[("host", "evil.example.com")]),
			"192.168.1.20",
		);
		assert_eq!(
			status_of(lan_context(true), request).await,
			StatusCode::FORBIDDEN
		);
	}

	#[tokio::test]
	async fn public_peer_is_rejected_even_with_token() {
		let uri = format!("/api/state?token={TOKEN}");
		let request = from_peer(
			get_request(&uri, &[("host", "192.168.1.5:7777")]),
			"8.8.8.8",
		);
		assert_eq!(
			status_of(lan_context(true), request).await,
			StatusCode::FORBIDDEN
		);
	}

	#[tokio::test]
	async fn lan_off_rejects_private_peer() {
		let uri = format!("/api/state?token={TOKEN}");
		let request = from_peer(
			get_request(&uri, &[("host", "192.168.1.5:7777")]),
			"192.168.1.20",
		);
		assert_eq!(
			status_of(lan_context(false), request).await,
			StatusCode::FORBIDDEN
		);
	}

	#[tokio::test]
	async fn loopback_peer_still_works_when_lan_is_on() {
		let request = from_peer(
			get_request("/api/state", &[("host", "127.0.0.1:7777")]),
			"127.0.0.1",
		);
		assert_eq!(status_of(lan_context(true), request).await, StatusCode::OK);
	}

	#[test]
	fn token_comparison() {
		assert!(token_matches("abcdef0123456789", "abcdef0123456789"));
		assert!(!token_matches("abcdef0123456789", "abcdef0123456788"));
		assert!(!token_matches("abcdef0123456789", "abc"));
		assert!(!token_matches("", ""));
	}

	#[test]
	fn lan_host_detection() {
		assert!(is_lan_host("192.168.1.5:7777"));
		assert!(is_lan_host("10.0.0.2"));
		assert!(is_lan_host("172.16.4.4:80"));
		assert!(is_lan_host("my-pc"));
		assert!(is_lan_host("my-pc.local:7777"));
		assert!(is_lan_host("[fd12::1]:7777"));
		assert!(!is_lan_host("8.8.8.8"));
		assert!(!is_lan_host("172.32.0.1"));
		assert!(!is_lan_host("evil.example.com"));
		assert!(!is_lan_host("192.168.1.5.evil.com"));
		assert!(!is_lan_host(""));
	}

	#[test]
	fn tailscale_range_is_trusted_net() {
		assert!(is_private_ip("100.64.0.1".parse().unwrap()));
		assert!(is_private_ip("100.127.255.254".parse().unwrap()));
		assert!(!is_private_ip("100.63.255.255".parse().unwrap()));
		assert!(!is_private_ip("100.128.0.1".parse().unwrap()));
		assert!(is_lan_host("100.101.102.103:7777"));
	}

	#[test]
	fn private_ip_detection() {
		assert!(is_private_ip("192.168.0.1".parse().unwrap()));
		assert!(is_private_ip("169.254.1.1".parse().unwrap()));
		assert!(is_private_ip("fe80::1".parse().unwrap()));
		assert!(is_private_ip("::ffff:192.168.0.9".parse().unwrap()));
		assert!(!is_private_ip("1.1.1.1".parse().unwrap()));
		assert!(!is_private_ip("2001:db8::1".parse().unwrap()));
	}

	#[test]
	fn local_host_detection() {
		assert!(is_local_host("127.0.0.1:7777"));
		assert!(is_local_host("localhost"));
		assert!(!is_local_host("pc.example.ts.net"));
		assert!(!is_local_host("127.0.0.1.evil.example"));
	}
}
