// 原生 js，沒有建置步驟。
// Opens the WebSocket as early as possible, in the head, so the connection is made while the big
// scripts (xterm.js) are still downloading. On a slow link that saves one or two round trips.
// remote.js picks the socket up later and replays what arrived in between.
// 盡早在 head 裡開 WebSocket，這樣大型腳本（xterm.js）還在下載時連線就已經在建立。
// 慢速連線下可以省一到兩個來回。remote.js 稍後接手這條連線，並重播這段期間收到的訊息。
"use strict";

// ws on plain http (local tests), wss on https (Tailscale). 一般 http（本機測試）用 ws，https（Tailscale）用 wss。
let scheme = "ws";
if (location.protocol === "https:") {
	scheme = "wss";
}
window.pocketSocket = new WebSocket(`${scheme}://${location.host}/ws`);
window.pocketSocket.binaryType = "arraybuffer";
// Messages that arrive before remote.js is ready. remote.js sets this to null when it takes over.
// remote.js 準備好之前收到的訊息。remote.js 接手時會把它設成 null。
window.pocketBacklog = [];
window.pocketSocket.addEventListener("message", (event) => {
	if (window.pocketBacklog) {
		window.pocketBacklog.push(event);
	}
});
