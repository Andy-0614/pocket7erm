// 原生 js + xterm.js 6，沒有建置步驟。
// Remote terminal client: binary frames in = shell output, text frames out = keys and size.
// 遠端終端機客戶端：收到的二進位 = shell 輸出，送出的文字 = 按鍵與大小。
"use strict";

// Two languages only. 只有兩種語系。
const TEXT = navigator.language.toLowerCase().startsWith("zh")
	? { live: "已連線", ended: "shell 已結束", lost: "連線中斷，重新整理可重連" }
	: { live: "connected", ended: "shell ended", lost: "disconnected, reload to reconnect" };

const bar = document.getElementById("bar");
const term = new Terminal({ cursorBlink: true, fontSize: 14, scrollback: 5000 });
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
term.onData((keys) => {
	if (socket.readyState === WebSocket.OPEN) {
		socket.send(`i${keys}`);
	}
});
window.addEventListener("resize", sendSize);
