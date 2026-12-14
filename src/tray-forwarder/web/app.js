// 原生 js，沒有建置步驟。語系代碼：zh-tw、en。
"use strict";

const I18N = {
	"zh-tw": {
		app_title: "系統匣轉發器",
		language: "語言",
		state_on: "已開啟",
		state_off: "已關閉",
		target_on: "轉發中 → 127.0.0.1:{port}",
		target_off: "目前沒有在轉發",
		users: "使用者",
		terminal: "終端機",
		terminal_open: "開啟終端機",
		terminal_close: "關閉",
		offline: "連不上電腦，確認 Tailscale 已連線",
		working: "處理中…",
		err_forbidden: "沒有權限：這個帳號不在允許清單裡",
		err_unknown_user: "找不到這個使用者",
		err_network: "連線失敗，請稍後再試",
		err_shell: "無法開啟 shell：{detail}",
		err_generic: "發生錯誤（{status}）",
		terminal_ended: "終端機已結束",
	},
	en: {
		app_title: "Tray Forwarder",
		language: "Language",
		state_on: "On",
		state_off: "Off",
		target_on: "Forwarding → 127.0.0.1:{port}",
		target_off: "Not forwarding",
		users: "Users",
		terminal: "Terminal",
		terminal_open: "Open terminal",
		terminal_close: "Close",
		offline: "Cannot reach the computer. Check that Tailscale is connected.",
		working: "Working…",
		err_forbidden: "Not allowed: this account is not on the allow list",
		err_unknown_user: "Unknown user",
		err_network: "Connection failed, try again",
		err_shell: "Cannot open shell: {detail}",
		err_generic: "Something went wrong ({status})",
		terminal_ended: "Terminal ended",
	},
};

// 區網 QR Code 的網址帶 token，cookie 種好後把它從網址列拿掉，避免留在瀏覽紀錄與截圖裡
if (location.search.includes("token=")) {
	history.replaceState(null, "", location.pathname);
}

let currentLang = pickLanguage();
let currentState = null;

function pickLanguage() {
	const saved = localStorage.getItem("lang");
	if (saved && I18N[saved]) {
		return saved;
	}
	const browser = (navigator.language || "").toLowerCase();
	return browser.startsWith("zh") ? "zh-tw" : "en";
}

function t(key, values) {
	let text = (I18N[currentLang] && I18N[currentLang][key]) || I18N.en[key] || key;
	for (const name in values || {}) {
		text = text.replace("{" + name + "}", values[name]);
	}
	return text;
}

function applyLanguage() {
	document.documentElement.lang = currentLang === "zh-tw" ? "zh-TW" : "en";
	for (const element of document.querySelectorAll("[data-i18n]")) {
		element.textContent = t(element.dataset.i18n);
	}
	document.title = t("app_title");
	document.getElementById("lang-select").value = currentLang;
	if (currentState) {
		render(currentState);
	}
}

// ---------- 畫面 ----------

const toggleButton = document.getElementById("toggle");
const toggleLabel = document.getElementById("toggle-label");
const targetLine = document.getElementById("target");
const usersBox = document.getElementById("users");
const messageLine = document.getElementById("message");
const offlineBanner = document.getElementById("offline");
const terminalSection = document.getElementById("terminal-section");

function render(state) {
	currentState = state;
	toggleButton.setAttribute("aria-pressed", String(state.enabled));
	toggleLabel.textContent = t(state.enabled ? "state_on" : "state_off");

	let port = null;
	for (const user of state.users) {
		if (user.name === state.current_user) {
			port = user.target_port;
		}
	}
	targetLine.textContent = state.enabled && port !== null ? t("target_on", { port: port }) : t("target_off");

	usersBox.replaceChildren();
	for (const user of state.users) {
		const button = document.createElement("button");
		button.type = "button";
		button.className = "user";
		button.setAttribute("aria-pressed", String(user.name === state.current_user));
		const name = document.createElement("span");
		name.textContent = user.name;
		const portText = document.createElement("span");
		portText.className = "port";
		portText.textContent = ":" + user.target_port;
		button.append(name, portText);
		button.addEventListener("click", () => selectUser(user.name, button));
		usersBox.append(button);
	}
	terminalSection.hidden = !state.terminal_enabled;
}

function showMessage(text) {
	messageLine.textContent = text;
}

// ---------- API ----------

async function post(path, body, button) {
	const originalText = button ? button.textContent : "";
	if (button) {
		button.disabled = true;
		if (!button.classList.contains("user") && button !== toggleButton) {
			button.textContent = t("working");
		}
	}
	showMessage("");
	try {
		const response = await fetch(path, {
			method: "POST",
			headers: { "Content-Type": "application/json" },
			body: JSON.stringify(body),
		});
		if (response.ok) {
			render(await response.json());
		} else if (response.status === 403) {
			showMessage(t("err_forbidden"));
		} else if (response.status === 400) {
			showMessage(t("err_unknown_user"));
		} else {
			showMessage(t("err_generic", { status: response.status }));
		}
	} catch (error) {
		showMessage(t("err_network"));
	} finally {
		if (button) {
			button.disabled = false;
			if (!button.classList.contains("user") && button !== toggleButton) {
				button.textContent = originalText;
			}
		}
	}
}

function selectUser(name, button) {
	return post("/api/user", { name: name }, button);
}

toggleButton.addEventListener("click", () => {
	const wantEnabled = !(currentState && currentState.enabled);
	return post("/api/enabled", { enabled: wantEnabled }, toggleButton);
});

// ---------- 即時同步 ----------

function connectEvents() {
	const source = new EventSource("/api/events");
	source.onmessage = (event) => {
		offlineBanner.hidden = true;
		render(JSON.parse(event.data));
	};
	// EventSource 斷線會自己重連，這裡只負責顯示離線橫幅
	source.onerror = () => {
		offlineBanner.hidden = false;
	};
}

// ---------- 終端機 ----------

let terminal = null;
let fitAddon = null;
let socket = null;

const terminalWrap = document.getElementById("terminal-wrap");
const terminalOpen = document.getElementById("terminal-open");

function sendToTerminal(message) {
	if (socket && socket.readyState === WebSocket.OPEN) {
		socket.send(JSON.stringify(message));
	}
}

function sendSize() {
	if (terminal) {
		sendToTerminal({ t: "r", c: terminal.cols, r: terminal.rows });
	}
}

function openTerminal() {
	terminalWrap.hidden = false;
	terminalOpen.hidden = true;
	terminal = new Terminal({
		fontFamily: '"JetBrains Mono", ui-monospace, Consolas, monospace',
		fontSize: 14,
		cursorBlink: true,
		theme: { background: "#16161e", foreground: "#c0caf5", cursor: "#7aa2f7" },
	});
	fitAddon = new FitAddon.FitAddon();
	terminal.loadAddon(fitAddon);
	terminal.open(document.getElementById("terminal"));
	fitAddon.fit();

	const scheme = location.protocol === "https:" ? "wss:" : "ws:";
	socket = new WebSocket(scheme + "//" + location.host + "/api/terminal");
	socket.binaryType = "arraybuffer";
	socket.onopen = () => {
		fitAddon.fit();
		sendSize();
		terminal.focus();
	};
	socket.onmessage = (event) => {
		if (typeof event.data === "string") {
			const message = JSON.parse(event.data);
			if (message.t === "error") {
				terminal.write("\r\n" + t("err_shell", { detail: message.detail || "" }) + "\r\n");
			}
			return;
		}
		terminal.write(new Uint8Array(event.data));
	};
	socket.onclose = () => {
		if (terminal) {
			terminal.write("\r\n" + t("terminal_ended") + "\r\n");
		}
	};
	terminal.onData((data) => sendToTerminal({ t: "i", d: data }));
	terminal.onResize(() => sendSize());
}

function closeTerminal() {
	if (socket) {
		socket.close();
		socket = null;
	}
	if (terminal) {
		terminal.dispose();
		terminal = null;
	}
	terminalWrap.hidden = true;
	terminalOpen.hidden = false;
}

terminalOpen.addEventListener("click", openTerminal);
document.getElementById("terminal-close").addEventListener("click", closeTerminal);
document.getElementById("keys").addEventListener("click", (event) => {
	const button = event.target.closest("button[data-seq]");
	if (button) {
		sendToTerminal({ t: "i", d: button.dataset.seq });
		if (terminal) {
			terminal.focus();
		}
	}
});
window.addEventListener("resize", () => {
	if (fitAddon) {
		fitAddon.fit();
	}
});

// ---------- 啟動 ----------

document.getElementById("lang-select").addEventListener("change", (event) => {
	currentLang = event.target.value;
	localStorage.setItem("lang", currentLang);
	applyLanguage();
});

applyLanguage();
connectEvents();
if ("serviceWorker" in navigator) {
	navigator.serviceWorker.register("/sw.js").catch(() => {});
}
