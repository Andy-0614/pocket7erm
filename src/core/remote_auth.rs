// rust 1.96 + sha2 0.11 + getrandom 0.4 + subtle 2.6
// Remote access identity check. Only the Tailscale owner of this PC may connect.
// 遠端連線的身分檢查。只有這台電腦的 Tailscale 擁有者能連。
//
// No password and no token exist. The owner login is stored only as a salted SHA-256 hash,
// so the config file never holds the plain account name.
// 沒有密碼、沒有 token。擁有者帳號只以「隨機鹽 + SHA-256」存放，設定檔裡看不到明文帳號。

use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

/// Header that `tailscale serve` adds after it verified the caller. Serve strips any client-sent copy.
/// `tailscale serve` 驗證完來電者後加上的標頭；客戶端自己送的同名標頭會被 serve 移除。
pub const LOGIN_HEADER: &str = "tailscale-user-login";

/// A salted hash of the owner login. Both parts are lowercase hex.
/// 擁有者帳號的加鹽雜湊，兩段都是小寫十六進位。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnerHash {
	pub salt: String,
	pub hash: String,
}

fn to_hex(bytes: &[u8]) -> String {
	let mut out = String::with_capacity(bytes.len() * 2);
	for byte in bytes {
		out.push_str(&format!("{byte:02x}"));
	}
	out
}

fn digest(salt: &str, login: &str) -> String {
	let mut hasher = Sha256::new();
	hasher.update(salt.as_bytes());
	hasher.update(b":");
	hasher.update(login.trim().to_lowercase().as_bytes());
	to_hex(&hasher.finalize())
}

/// Make a fresh random salt (16 bytes).
/// 產生新的隨機鹽（16 位元組）。
pub fn new_salt() -> Result<String, String> {
	let mut buffer = [0u8; 16];
	getrandom::fill(&mut buffer).map_err(|error| error.to_string())?;
	Ok(to_hex(&buffer))
}

/// Hash `login` with a new salt, for storing in the config.
/// 用新的鹽雜湊 `login`，存進設定檔用。
pub fn hash_owner(login: &str) -> Result<OwnerHash, String> {
	let salt = new_salt()?;
	let hash = digest(&salt, login);
	Ok(OwnerHash { salt, hash })
}

/// Does `login` match the stored owner? The comparison takes the same time for any input.
/// `login` 是否等於已存的擁有者？比對耗時與內容無關，防時間差攻擊。
pub fn is_owner(owner: &OwnerHash, login: &str) -> bool {
	if login.trim().is_empty() || owner.hash.is_empty() {
		return false;
	}
	let candidate = digest(&owner.salt, login);
	candidate.as_bytes().ct_eq(owner.hash.as_bytes()).into()
}

/// Is the request's Host the expected Tailscale name? Blocks DNS rebinding from a local browser.
/// 請求的 Host 是否為預期的 Tailscale 名稱？擋掉本機瀏覽器的 DNS rebinding。
pub fn host_allowed(host: &str, expected: &str) -> bool {
	let name = host.split(':').next().unwrap_or("").to_lowercase();
	!expected.is_empty() && name == expected.trim_end_matches('.').to_lowercase()
}

/// Does the WebSocket Origin match the page's own host? Blocks cross-site WebSocket hijacking.
/// WebSocket 的 Origin 是否等於頁面自己的主機？擋掉跨站劫持。
pub fn origin_allowed(origin: &str, expected_host: &str) -> bool {
	let Some(rest) = origin.strip_prefix("https://") else {
		return false;
	};
	host_allowed(rest, expected_host)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn owner_matches_only_the_same_login() {
		let owner = hash_owner("Alice@Example.com").expect("hash");
		assert!(is_owner(&owner, "alice@example.com "));
		assert!(!is_owner(&owner, "mallory@example.com"));
		assert!(!is_owner(&owner, ""));
	}

	#[test]
	fn salt_differs_each_time() {
		let a = hash_owner("a@b.c").expect("hash");
		let b = hash_owner("a@b.c").expect("hash");
		assert_ne!(a.salt, b.salt);
		assert_ne!(a.hash, b.hash);
		assert!(!a.hash.contains("a@b.c"));
	}

	#[test]
	fn host_and_origin_are_checked() {
		assert!(host_allowed("pc.tail1234.ts.net", "pc.tail1234.ts.net."));
		assert!(!host_allowed("evil.com", "pc.tail1234.ts.net."));
		assert!(!host_allowed("pc.tail1234.ts.net", ""));
		assert!(origin_allowed(
			"https://pc.tail1234.ts.net",
			"pc.tail1234.ts.net."
		));
		assert!(!origin_allowed(
			"http://pc.tail1234.ts.net",
			"pc.tail1234.ts.net."
		));
		assert!(!origin_allowed("https://evil.com", "pc.tail1234.ts.net."));
	}
}
