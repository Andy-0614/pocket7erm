// 原生 js，沒有建置步驟。
// Phone side of `uuu` and `ddd`: when you type one in the shell, the PC sends a short-lived token and
// this bar appears. `uuu` lets you pick files on the phone and uploads them to the shell's folder,
// `ddd` downloads what you named. The page never sees a path, only the token.
// 手機端的 `uuu` 與 `ddd`：在 shell 輸入其中一個，電腦會送來短時效的 token，這條列就會出現。
// `uuu` 讓你在手機選檔案並上傳到 shell 所在的資料夾，`ddd` 下載你指定的東西。頁面看不到路徑，只拿到 token。
"use strict";

// Wrapped in a function so its names never clash with remote.js, which shares the page scope.
// 包在函式裡，名稱才不會跟共用頁面範圍的 remote.js 衝突。
(function () {
	// Two languages only. 只有兩種語系。
	let TRANSFER_TEXT = {
		choose: "Choose files",
		done: "done",
		download: "Download",
		errors: {
			bad_filename: "That file name is not allowed.",
			not_found: "Not found in the shell's folder.",
			exists: "That name is already taken.",
			not_dir: "The shell's folder is not available.",
			too_big: "The file is too big (2 GB at most).",
			expired: "This request expired. Type the command again.",
			wrong_kind: "This request does not fit that action.",
			io: "The PC could not do that.",
			network: "Connection problem. Try again.",
		},
	};
	if (navigator.language.toLowerCase().startsWith("zh")) {
		TRANSFER_TEXT = {
			choose: "選擇檔案",
			done: "成功",
			download: "下載",
			errors: {
				bad_filename: "這個檔名不能用。",
				not_found: "在 shell 所在的資料夾找不到。",
				exists: "這個名稱已經有了。",
				not_dir: "shell 所在的資料夾無法使用。",
				too_big: "檔案太大（最多 2 GB）。",
				expired: "這個請求已過期，請再輸入一次指令。",
				wrong_kind: "這個請求不能做這個動作。",
				io: "電腦端沒辦法完成。",
				network: "連線有問題，請再試一次。",
			},
		};
	}

	// Icons come from Lucide (ISC license). Only these fixed strings reach innerHTML, text from the PC
	// is always put in with textContent.
	// 圖示來自 Lucide（ISC 授權）。只有這些固定字串會進 innerHTML，電腦傳來的文字一律用 textContent。
	const ICONS = {
		check: '<path d="M20 6 9 17l-5-5"/>',
		upload: '<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="m17 8-5-5-5 5"/><path d="M12 3v12"/>',
		download:
			'<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="m7 10 5 5 5-5"/><path d="M12 15V3"/>',
	};

	const bar = document.getElementById("transfer");
	const textEl = document.getElementById("transfer-text");
	const progress = document.getElementById("transfer-progress");
	const action = document.getElementById("transfer-action");
	const picker = document.getElementById("transfer-picker");

	// The offer on screen: { kind: "u" | "d", token }. 畫面上的邀請
	let current = null;

	function icon(name) {
		const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
		svg.setAttribute("viewBox", "0 0 24 24");
		svg.setAttribute("width", "20");
		svg.setAttribute("height", "20");
		svg.setAttribute("fill", "none");
		svg.setAttribute("stroke", "currentColor");
		svg.setAttribute("stroke-width", "2");
		svg.setAttribute("stroke-linecap", "round");
		svg.setAttribute("stroke-linejoin", "round");
		svg.setAttribute("aria-hidden", "true");
		svg.innerHTML = ICONS[name];
		return svg;
	}

	// JSON text to an object, {} when it is not JSON. JSON 文字轉物件，不是 JSON 就回 {}。
	function parseJson(text) {
		try {
			return JSON.parse(text);
		} catch {
			return {};
		}
	}

	// Keep printable characters only, and no quotes. 只留可顯示字元，並去掉引號。
	function plainName(name) {
		let out = "";
		for (const char of name) {
			const code = char.codePointAt(0);
			if (code < 32 || code === 127 || char === "'") {
				out += "_";
			} else {
				out += char;
			}
		}
		return out;
	}

	function say(text) {
		textEl.textContent = text;
		bar.hidden = false;
	}
	// An error stays for a few seconds, then the bar goes away by itself. 錯誤訊息停幾秒，列會自己消失。
	function sayError(code) {
		say(TRANSFER_TEXT.errors[code] || TRANSFER_TEXT.errors.io);
		setTimeout(() => {
			bar.hidden = true;
			textEl.textContent = "";
		}, 5000);
	}
	function setAction(iconName, label) {
		action.replaceChildren(icon(iconName), document.createTextNode(label));
		action.hidden = false;
		bar.hidden = false;
	}

	// A key press or tap just before the offer lets the browser open a file picker or start a download
	// by itself. Without it the button is there for the user to tap.
	// 邀請前剛好有按鍵或點擊時，瀏覽器才讓頁面自己開檔案選擇器或開始下載。沒有的話，就由使用者點按鈕。
	function hasGesture() {
		return Boolean(navigator.userActivation && navigator.userActivation.isActive);
	}

	// A small pop-up with a check mark, like a dialog saying "done", gone after 3 seconds.
	// 小彈窗加一個勾，像對話框說「成功」，3 秒後消失。
	const toastEl = document.createElement("div");
	toastEl.id = "toast";
	toastEl.setAttribute("role", "status");
	toastEl.hidden = true;
	let toastTimer = 0;
	function toast(command) {
		const label = document.createElement("span");
		label.textContent = `${command} ${TRANSFER_TEXT.done}`;
		toastEl.replaceChildren(icon("check"), label);
		toastEl.hidden = false;
		clearTimeout(toastTimer);
		toastTimer = setTimeout(() => {
			toastEl.hidden = true;
		}, 3000);
	}
	document.body.append(toastEl);

	function startDownload(token, name) {
		toast(`ddd ${name}`);
		const link = document.createElement("a");
		link.href = `/api/download?token=${encodeURIComponent(token)}`;
		link.download = "";
		document.body.append(link);
		link.click();
		link.remove();
	}

	// Upload one file with progress. XMLHttpRequest, because fetch cannot report upload progress.
	// 上傳一個檔案並顯示進度。用 XMLHttpRequest，因為 fetch 拿不到上傳進度。
	function sendOne(file, token) {
		return new Promise((resolve) => {
			const request = new XMLHttpRequest();
			const query = new URLSearchParams({ token: token, name: file.name });
			request.open("POST", `/api/upload?${query}`);
			request.setRequestHeader("x-pocket7erm", "1");
			request.upload.addEventListener("progress", (event) => {
				if (event.lengthComputable) {
					progress.value = event.loaded;
					progress.max = event.total;
				}
			});
			request.addEventListener("load", () => {
				if (request.status !== 200) {
					sayError(parseJson(request.responseText).error || "io");
				}
				resolve(request.status === 200);
			});
			request.addEventListener("error", () => {
				sayError("network");
				resolve(false);
			});
			bar.hidden = false;
			progress.hidden = false;
			progress.value = 0;
			request.send(file);
		});
	}

	// Files chosen on the phone wait here until the user sends `uuu <names>` with Enter.
	// 在手機選好的檔案先放這裡，等使用者按 Enter 送出 `uuu <檔名>`。
	let pending = null;
	// Types text into the shell without Enter, set by remote.js. 把文字打進 shell 但不按 Enter，由 remote.js 設定。
	let typeIntoShell = () => {};

	async function uploadAll(files, token) {
		textEl.textContent = "";
		const saved = [];
		for (const file of files) {
			if (await sendOne(file, token)) {
				saved.push(file.name);
			}
		}
		progress.hidden = true;
		if (saved.length > 0) {
			toast(`uuu ${saved.join(", ")}`);
		}
		if (textEl.textContent === "") {
			bar.hidden = true;
		}
	}

	action.addEventListener("click", () => {
		if (!current) {
			return;
		}
		if (current.kind === "u") {
			picker.click();
		} else {
			startDownload(current.token, current.name);
		}
	});
	picker.addEventListener("change", () => {
		const chosen = Array.from(picker.files);
		picker.value = "";
		if (chosen.length === 0) {
			bar.hidden = true;
			return;
		}
		pending = chosen;
		bar.hidden = true;
		// The command line becomes `uuu name1 name2`; Enter sends it. Control characters and quotes
		// are dropped so a strange name can never press Enter or end the quoting by itself.
		// 命令列變成 `uuu 檔名1 檔名2`，按 Enter 才送出。控制字元與引號會拿掉，怪名字不會自己按 Enter 或結束引號。
		const names = chosen.map((file) => `'${plainName(file.name)}'`);
		typeIntoShell(`uuu ${names.join(" ")}`);
	});

	// An offer from the PC: { k: "u" | "d" | "e", t: token, n: name or error code, z: zip }.
	// 電腦送來的邀請：{ k: "u" | "d" | "e", t: token, n: 名稱或錯誤代碼, z: 是否為 zip }。
	window.PocketTransfer = {
		setTyper: (typer) => {
			typeIntoShell = typer;
		},
		offer: (text) => {
			const offer = parseJson(text);
			textEl.textContent = "";
			progress.hidden = true;
			if (offer.k === "e") {
				current = null;
				action.hidden = true;
				pending = null;
				sayError(offer.n);
				return;
			}
			if (offer.k === "u" && pending) {
				// The second `uuu`, with the chosen names: send them now.
				// 第二次的 `uuu`（帶著選好的檔名）：現在上傳。
				const files = pending;
				pending = null;
				action.hidden = true;
				uploadAll(files, offer.t);
			} else if (offer.k === "u") {
				current = { kind: "u", token: offer.t };
				// Typing the command is the tap that lets the page open the picker by itself; the button shows only if the browser refuses.
				// 輸入指令就是讓頁面能自己開選擇器的那一下點擊；瀏覽器不允許時才顯示按鈕。
				if (hasGesture()) {
					bar.hidden = true;
					picker.click();
				} else {
					setAction("upload", TRANSFER_TEXT.choose);
				}
			} else if (offer.k === "d") {
				current = { kind: "d", token: offer.t, name: offer.n };
				if (hasGesture()) {
					bar.hidden = true;
					startDownload(offer.t, offer.n);
				} else {
					setAction("download", TRANSFER_TEXT.download);
				}
			}
		},
	};
})();
