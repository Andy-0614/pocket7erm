// 原生 js + xterm.js 6，沒有建置步驟。
// Remote terminal client: binary frames in = shell output, text frames out = keys and size.
// 遠端終端機客戶端：收到的二進位 = shell 輸出，送出的文字 = 按鍵與大小。
"use strict";

// Two languages only. 只有兩種語系。
const TEXT = navigator.language.toLowerCase().startsWith("zh")
	? { live: "已連線", ended: "shell 已結束", lost: "連線中斷，重新整理可重連" }
	: { live: "connected", ended: "shell ended", lost: "disconnected, reload to reconnect" };

const bar = document.getElementById("bar");
const term = new Terminal({
	cursorBlink: true,
	fontSize: TermExtras.loadSize(14),
	scrollback: 5000,
	fontFamily: TermExtras.fontFamily,
	theme: TermExtras.theme,
});
const fit = new FitAddon.FitAddon();
term.loadAddon(fit);
term.open(document.getElementById("term"));

// wss only: the page itself was served over https by Tailscale.
// 只用 wss：頁面本身就是 Tailscale 提供的 https。
const socket = new WebSocket(`wss://${location.host}/ws`);
socket.binaryType = "arraybuffer";

function sendSize() {
	fit.fit();
	if (socket.readyState === WebSocket.OPEN) {
		socket.send(`r${term.cols},${term.rows}`);
	}
}

socket.addEventListener("open", () => {
	bar.textContent = TEXT.live;
	sendSize();
	term.focus();
});
socket.addEventListener("message", (event) => {
	if (typeof event.data === "string") {
		// "x" = the shell ended. "x" 代表 shell 結束
		bar.textContent = TEXT.ended;
		return;
	}
	term.write(new Uint8Array(event.data));
});
socket.addEventListener("close", () => {
	bar.textContent = TEXT.lost;
});
// Shared with the desktop window: key row (Esc, Ctrl, Alt, Fn, arrows) and pinch to change font size.
// 與桌面視窗共用：功能鍵列（Esc、Ctrl、Alt、Fn、方向鍵）與雙指縮放字體。
TermExtras.attach({
	term: term,
	fit: fit,
	send: (keys) => {
		if (socket.readyState === WebSocket.OPEN) {
			socket.send(`i${keys}`);
		}
	},
	keysEl: document.getElementById("keys"),
	element: document.getElementById("term"),
});
// A new font size changes the grid, so tell the shell.
// 字體大小改變會讓欄列數變動，要通知 shell。
term.onResize(() => {
	if (socket.readyState === WebSocket.OPEN) {
		socket.send(`r${term.cols},${term.rows}`);
	}
});
window.addEventListener("resize", sendSize);
