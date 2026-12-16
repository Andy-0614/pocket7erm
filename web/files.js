// 原生 js，沒有建置步驟。
// File panel of the phone page: browse, upload, download, new folder, rename and delete inside the
// one transfer folder of the PC. All paths are relative to that folder, the PC checks them again.
// 手機頁面的檔案面板：在電腦的唯一傳輸資料夾裡瀏覽、上傳、下載、建資料夾、改名與刪除。
// 路徑一律相對於該資料夾，電腦端還會再檢查一次。
"use strict";

// Two languages only. 只有兩種語系。
let FILES_TEXT = {
	title: "Files",
	root: "Transfer folder",
	up: "Up one folder",
	upload: "Upload",
	newFolder: "New folder",
	rename: "Rename",
	remove: "Delete",
	close: "Close",
	empty: "This folder is empty",
	loading: "Loading…",
	folderName: "Folder name",
	newName: "New name",
	ok: "OK",
	cancel: "Cancel",
	confirmDelete: "Delete this item?",
	sending: "Uploading",
	sent: "Uploaded",
	saved: "saved as",
	errors: {
		bad_path: "That name or path is not allowed.",
		not_found: "Not found.",
		exists: "That name is already taken.",
		not_dir: "That is not a folder.",
		is_dir: "That is a folder.",
		not_empty: "The folder is not empty. Delete what is inside first.",
		too_big: "The file is too big (2 GB at most).",
		unavailable: "The transfer folder is not available on the PC.",
		io: "The PC could not do that.",
		network: "Connection problem. Try again.",
	},
};
if (navigator.language.toLowerCase().startsWith("zh")) {
	FILES_TEXT = {
		title: "檔案",
		root: "傳輸資料夾",
		up: "回上一層",
		upload: "上傳",
		newFolder: "新資料夾",
		rename: "改名",
		remove: "刪除",
		close: "關閉",
		empty: "這個資料夾是空的",
		loading: "讀取中…",
		folderName: "資料夾名稱",
		newName: "新名稱",
		ok: "確定",
		cancel: "取消",
		confirmDelete: "要刪除這一項嗎？",
		sending: "上傳中",
		sent: "上傳完成",
		saved: "存成",
		errors: {
			bad_path: "這個名稱或路徑不能用。",
			not_found: "找不到。",
			exists: "這個名稱已經有了。",
			not_dir: "這不是資料夾。",
			is_dir: "這是資料夾。",
			not_empty: "資料夾不是空的，請先刪掉裡面的東西。",
			too_big: "檔案太大（最多 2 GB）。",
			unavailable: "電腦上的傳輸資料夾無法使用。",
			io: "電腦端沒辦法完成。",
			network: "連線有問題，請再試一次。",
		},
	};
}

// Icons come from Lucide (ISC license). Only these fixed strings ever reach innerHTML,
// names from the PC are always put in with textContent.
// 圖示來自 Lucide（ISC 授權）。只有這些固定字串會進 innerHTML，電腦傳來的名稱一律用 textContent。
const ICONS = {
	files: '<path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/>',
	folder: '<path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/>',
	file: '<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/>',
	upload: '<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="m17 8-5-5-5 5"/><path d="M12 3v12"/>',
	folderPlus:
		'<path d="M12 10v6"/><path d="M9 13h6"/><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/>',
	pencil: '<path d="M17 3a2.85 2.83 0 1 1 4 4L7.5 20.5 2 22l1.5-5.5Z"/><path d="m15 5 4 4"/>',
	trash: '<path d="M3 6h18"/><path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"/><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/><path d="M10 11v6"/><path d="M14 11v6"/>',
	x: '<path d="M18 6 6 18"/><path d="m6 6 12 12"/>',
	arrowUp: '<path d="m5 12 7-7 7 7"/><path d="M12 19V5"/>',
};

const panel = document.getElementById("files");
const openButton = document.getElementById("files-btn");
const listEl = document.getElementById("files-list");
const pathEl = document.getElementById("files-path");
const noteEl = document.getElementById("files-note");
const askEl = document.getElementById("files-ask");
const askLabel = document.getElementById("files-ask-label");
const askInput = document.getElementById("files-ask-input");
const picker = document.getElementById("files-picker");
const progress = document.getElementById("files-progress");

// Current folder as a list of names, [] is the transfer folder itself. 目前資料夾的名稱串列，[] 是傳輸資料夾本身。
let here = [];
// What the ask bar will do on OK: (text) => void. 詢問列按確定要做的事
let askAction = null;

function setIcon(element, name) {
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
	element.prepend(svg);
}

function joinPath(parts) {
	return parts.join("/");
}
function childPath(name) {
	return joinPath(here.concat([name]));
}
function query(values) {
	return new URLSearchParams(values).toString();
}

function say(text) {
	noteEl.textContent = text;
}
function sayError(code) {
	say(FILES_TEXT.errors[code] || FILES_TEXT.errors.io);
}

// JSON text to an object, {} when it is not JSON. JSON 文字轉物件，不是 JSON 就回 {}。
function parseJson(text) {
	try {
		return JSON.parse(text);
	} catch {
		return {};
	}
}

// One request to the PC. Resolves to the JSON answer, rejects with an error code.
// 對電腦送一個請求。成功得到 JSON，失敗以錯誤代碼拒絕。
async function call(url, method) {
	const response = await fetch(url, {
		method: method,
		headers: { "x-pocket7erm": "1" },
		cache: "no-store",
	}).catch(() => null);
	if (response === null) {
		throw new Error("network");
	}
	const data = parseJson(await response.text().catch(() => ""));
	if (!response.ok) {
		throw new Error(data.error || "io");
	}
	return data;
}

function formatSize(bytes) {
	if (bytes < 1024) {
		return `${bytes} B`;
	}
	const units = ["KB", "MB", "GB"];
	let value = bytes / 1024;
	let unit = 0;
	while (value >= 1024 && unit < units.length - 1) {
		value /= 1024;
		unit += 1;
	}
	return `${value.toFixed(1)} ${units[unit]}`;
}
function formatDate(seconds) {
	if (!seconds) {
		return "";
	}
	return new Date(seconds * 1000).toLocaleString(navigator.language, {
		dateStyle: "short",
		timeStyle: "short",
	});
}

function makeButton(iconName, label, onClick) {
	const button = document.createElement("button");
	button.type = "button";
	button.className = "files-icon";
	button.setAttribute("aria-label", label);
	button.title = label;
	setIcon(button, iconName);
	button.addEventListener("click", onClick);
	return button;
}

function downloadFile(name) {
	const link = document.createElement("a");
	link.href = `/api/download?${query({ path: childPath(name) })}`;
	link.download = name;
	document.body.append(link);
	link.click();
	link.remove();
}

function renderRow(entry) {
	const row = document.createElement("li");
	const main = document.createElement("button");
	main.type = "button";
	main.className = "files-main";
	if (entry.dir) {
		setIcon(main, "folder");
	} else {
		setIcon(main, "file");
	}
	const text = document.createElement("span");
	text.className = "files-text";
	const name = document.createElement("span");
	name.className = "files-name";
	name.textContent = entry.name;
	const meta = document.createElement("span");
	meta.className = "files-meta";
	if (entry.dir) {
		meta.textContent = formatDate(entry.modified);
	} else {
		meta.textContent = `${formatSize(entry.size)} · ${formatDate(entry.modified)}`;
	}
	text.append(name, meta);
	main.append(text);
	main.addEventListener("click", () => {
		if (entry.dir) {
			here.push(entry.name);
			load();
		} else {
			downloadFile(entry.name);
		}
	});
	row.append(
		main,
		makeButton("pencil", FILES_TEXT.rename, () => {
			ask(FILES_TEXT.newName, entry.name, (value) =>
				change(
					"/api/rename",
					{ path: childPath(entry.name), to: value },
					FILES_TEXT.rename,
				),
			);
		}),
		makeButton("trash", FILES_TEXT.remove, () => {
			ask(FILES_TEXT.confirmDelete + " " + entry.name, null, () =>
				change("/api/rm", { path: childPath(entry.name) }, FILES_TEXT.remove),
			);
		}),
	);
	return row;
}

function renderPath() {
	pathEl.textContent = "/" + joinPath(here);
	if (here.length === 0) {
		pathEl.textContent = FILES_TEXT.root;
	}
	document.getElementById("files-up").disabled = here.length === 0;
}

// Load and draw the current folder. 讀取並畫出目前的資料夾。
async function load() {
	renderPath();
	say(FILES_TEXT.loading);
	listEl.replaceChildren();
	try {
		const data = await call(`/api/files?${query({ path: joinPath(here) })}`, "GET");
		for (const entry of data.entries) {
			listEl.append(renderRow(entry));
		}
		if (data.entries.length === 0) {
			say(FILES_TEXT.empty);
		} else {
			say("");
		}
	} catch (error) {
		// A folder that vanished: go back to the top instead of leaving a dead screen.
		// 資料夾不見了：回到最上層，不留一個壞掉的畫面。
		if (here.length > 0) {
			here = [];
			load();
		}
		sayError(error.message);
	}
}

// A change on the PC, then redraw. 在電腦上做一個改動，再重畫。
async function change(url, values, label) {
	try {
		await call(`${url}?${query(values)}`, "POST");
		await load();
		say(label);
	} catch (error) {
		sayError(error.message);
	}
}

// Ask bar: a text box (or only a question when `initial` is null), OK and Cancel.
// 詢問列：一個文字框（`initial` 為 null 時只問問題），加確定與取消。
function ask(label, initial, action) {
	askAction = action;
	askLabel.textContent = label;
	askInput.hidden = initial === null;
	askInput.value = initial || "";
	askEl.hidden = false;
	if (initial !== null) {
		askInput.focus();
		askInput.select();
	}
}
function closeAsk() {
	askEl.hidden = true;
	askAction = null;
}
function submitAsk() {
	const action = askAction;
	const value = askInput.value.trim();
	if (!action) {
		return;
	}
	if (!askInput.hidden && value === "") {
		return;
	}
	closeAsk();
	action(value);
}

// Upload one file with progress. XMLHttpRequest, because fetch cannot report upload progress.
// 上傳一個檔案並顯示進度。用 XMLHttpRequest，因為 fetch 拿不到上傳進度。
function sendOne(file) {
	return new Promise((resolve) => {
		const request = new XMLHttpRequest();
		const url = `/api/upload?${query({ path: joinPath(here), name: file.name })}`;
		request.open("POST", url);
		request.setRequestHeader("x-pocket7erm", "1");
		request.upload.addEventListener("progress", (event) => {
			if (event.lengthComputable) {
				progress.value = event.loaded;
				progress.max = event.total;
			}
		});
		request.addEventListener("load", () => {
			const data = parseJson(request.responseText);
			if (request.status === 200) {
				if (data.name && data.name !== file.name) {
					say(`${FILES_TEXT.sent}: ${file.name} → ${FILES_TEXT.saved} ${data.name}`);
				} else {
					say(`${FILES_TEXT.sent}: ${file.name}`);
				}
			} else {
				sayError(data.error || "io");
			}
			resolve();
		});
		request.addEventListener("error", () => {
			sayError("network");
			resolve();
		});
		say(`${FILES_TEXT.sending}: ${file.name}`);
		progress.hidden = false;
		progress.value = 0;
		request.send(file);
	});
}

async function uploadAll(files) {
	for (const file of files) {
		await sendOne(file);
	}
	progress.hidden = true;
	const keep = noteEl.textContent;
	await load();
	say(keep);
}

function openPanel() {
	panel.hidden = false;
	here = [];
	closeAsk();
	load();
}
function closePanel() {
	panel.hidden = true;
	closeAsk();
}

// Fixed labels, in the page's language. 固定的標籤，用頁面的語言。
document.getElementById("files-title").textContent = FILES_TEXT.title;
askInput.placeholder = FILES_TEXT.folderName;
document.getElementById("files-ask-ok").textContent = FILES_TEXT.ok;
document.getElementById("files-ask-cancel").textContent = FILES_TEXT.cancel;
openButton.setAttribute("aria-label", FILES_TEXT.title);
setIcon(openButton, "files");

const tools = document.getElementById("files-tools");
const upButton = makeButton("arrowUp", FILES_TEXT.up, () => {
	here.pop();
	load();
});
upButton.id = "files-up";
tools.append(
	upButton,
	makeButton("upload", FILES_TEXT.upload, () => picker.click()),
	makeButton("folderPlus", FILES_TEXT.newFolder, () => {
		ask(FILES_TEXT.folderName, "", (value) =>
			change("/api/mkdir", { path: childPath(value) }, FILES_TEXT.newFolder),
		);
	}),
	makeButton("x", FILES_TEXT.close, closePanel),
);

openButton.addEventListener("click", openPanel);
picker.addEventListener("change", () => {
	const chosen = Array.from(picker.files);
	picker.value = "";
	uploadAll(chosen);
});
document.getElementById("files-ask-ok").addEventListener("click", submitAsk);
document.getElementById("files-ask-cancel").addEventListener("click", closeAsk);
askInput.addEventListener("keydown", (event) => {
	if (event.key === "Enter") {
		submitAsk();
	}
});
