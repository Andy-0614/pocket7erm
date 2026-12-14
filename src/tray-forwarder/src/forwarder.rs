// rust 1.96 + tokio 1.54
// TCP 轉發器：每個新連線依目前狀態決定轉到哪個端口，不解析內容，任何 TCP 協定都通。

use std::io;
use std::time::Duration;

use tokio::io::copy_bidirectional;
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{sleep, timeout};
use tracing::{debug, info, warn};

use crate::state::SharedState;

/// 連到目標端口最多等幾秒
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// 預設只綁本機，避免變成開放的跳板。lan 為 true 時綁所有網卡，區網裡的裝置也能連。
/// 轉發端口本身沒有任何驗證，只在信任的網路開。
pub async fn bind(port: u16, lan: bool) -> io::Result<TcpListener> {
	let host: &str = if lan { "0.0.0.0" } else { "127.0.0.1" };
	TcpListener::bind((host, port)).await
}

/// 接受連線並轉發，永遠不會自己結束。
/// 切換使用者只影響新連線，已經建立的連線會跑到結束。
pub async fn serve(listener: TcpListener, state: SharedState) {
	loop {
		let (client, peer) = match listener.accept().await {
			Ok(accepted) => accepted,
			Err(error) => {
				warn!("accept failed: {error}");
				sleep(Duration::from_millis(100)).await;
				continue;
			}
		};
		let target: Option<u16> = state.snapshot().target_port();
		match target {
			None => {
				debug!("forwarding is off, rejected {peer}");
				drop(client);
			}
			Some(port) => {
				tokio::spawn(pipe(client, port));
			}
		}
	}
}

/// 把一個已接受的連線接到 127.0.0.1:port，兩邊資料互相搬到任一邊關閉。
async fn pipe(mut client: TcpStream, port: u16) {
	let connected = timeout(CONNECT_TIMEOUT, TcpStream::connect(("127.0.0.1", port))).await;
	match connected {
		Ok(Ok(mut upstream)) => match copy_bidirectional(&mut client, &mut upstream).await {
			Ok((up, down)) => {
				info!("connection closed -> :{port}, up {up} bytes, down {down} bytes")
			}
			Err(error) => debug!("connection aborted -> :{port}: {error}"),
		},
		Ok(Err(error)) => warn!("cannot reach 127.0.0.1:{port}: {error}"),
		Err(_) => warn!("connect to 127.0.0.1:{port} timed out"),
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::state::{AppState, UserEntry};
	use tokio::io::{AsyncReadExt, AsyncWriteExt};

	/// 開一個回聲伺服器，回傳它的端口。
	async fn start_echo() -> u16 {
		let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
		let port: u16 = listener.local_addr().unwrap().port();
		tokio::spawn(async move {
			loop {
				let (mut socket, _) = listener.accept().await.unwrap();
				tokio::spawn(async move {
					let mut buffer = [0u8; 64];
					loop {
						let count = socket.read(&mut buffer).await.unwrap_or(0);
						if count == 0 {
							break;
						}
						if socket.write_all(&buffer[..count]).await.is_err() {
							break;
						}
					}
				});
			}
		});
		port
	}

	/// 開一個固定回覆一個位元組標記的伺服器，用來分辨連到哪個目標。
	async fn start_tagger(tag: u8) -> u16 {
		let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
		let port: u16 = listener.local_addr().unwrap().port();
		tokio::spawn(async move {
			loop {
				let (mut socket, _) = listener.accept().await.unwrap();
				let _ = socket.write_all(&[tag]).await;
			}
		});
		port
	}

	async fn start_forwarder(state: SharedState) -> u16 {
		let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
		let port: u16 = listener.local_addr().unwrap().port();
		tokio::spawn(serve(listener, state));
		port
	}

	#[tokio::test]
	async fn forwards_bytes_when_enabled() {
		let echo_port = start_echo().await;
		let state = AppState::new(
			vec![UserEntry {
				name: "a".to_string(),
				target_port: echo_port,
			}],
			"a",
		)
		.unwrap();
		state.set_enabled(true);
		let forwarder_port = start_forwarder(state).await;

		let mut client = TcpStream::connect(("127.0.0.1", forwarder_port))
			.await
			.unwrap();
		client.write_all(b"hello").await.unwrap();
		let mut reply = [0u8; 5];
		timeout(Duration::from_secs(3), client.read_exact(&mut reply))
			.await
			.unwrap()
			.unwrap();
		assert_eq!(&reply, b"hello");
	}

	#[tokio::test]
	async fn closes_connection_when_disabled() {
		let echo_port = start_echo().await;
		let state = AppState::new(
			vec![UserEntry {
				name: "a".to_string(),
				target_port: echo_port,
			}],
			"a",
		)
		.unwrap();
		let forwarder_port = start_forwarder(state).await;

		let mut client = TcpStream::connect(("127.0.0.1", forwarder_port))
			.await
			.unwrap();
		let mut buffer = [0u8; 1];
		let count = timeout(Duration::from_secs(3), client.read(&mut buffer))
			.await
			.unwrap()
			.unwrap_or(0);
		assert_eq!(count, 0);
	}

	#[tokio::test]
	async fn new_connections_follow_selected_user() {
		let port_a = start_tagger(b'A').await;
		let port_b = start_tagger(b'B').await;
		let users = vec![
			UserEntry {
				name: "a".to_string(),
				target_port: port_a,
			},
			UserEntry {
				name: "b".to_string(),
				target_port: port_b,
			},
		];
		let state = AppState::new(users, "a").unwrap();
		state.set_enabled(true);
		let forwarder_port = start_forwarder(state.clone()).await;

		let mut first = TcpStream::connect(("127.0.0.1", forwarder_port))
			.await
			.unwrap();
		let mut tag = [0u8; 1];
		timeout(Duration::from_secs(3), first.read_exact(&mut tag))
			.await
			.unwrap()
			.unwrap();
		assert_eq!(tag[0], b'A');

		state.select_user("b").unwrap();
		let mut second = TcpStream::connect(("127.0.0.1", forwarder_port))
			.await
			.unwrap();
		timeout(Duration::from_secs(3), second.read_exact(&mut tag))
			.await
			.unwrap()
			.unwrap();
		assert_eq!(tag[0], b'B');
	}
}
