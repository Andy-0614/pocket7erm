// 原生 js service worker：離線時至少能打開畫面外殼，API 一律走網路
const CACHE_NAME = "tray-forwarder-shell-v1";
const SHELL = [
	"/",
	"/app.css",
	"/app.js",
	"/vendor/xterm.css",
	"/vendor/xterm.js",
	"/vendor/addon-fit.js",
	"/manifest.webmanifest",
	"/icons/icon.svg",
];

self.addEventListener("install", (event) => {
	event.waitUntil(caches.open(CACHE_NAME).then((cache) => cache.addAll(SHELL)));
	self.skipWaiting();
});

self.addEventListener("activate", (event) => {
	event.waitUntil(
		caches.keys().then((names) =>
			Promise.all(names.filter((name) => name !== CACHE_NAME).map((name) => caches.delete(name)))
		)
	);
	self.clients.claim();
});

self.addEventListener("fetch", (event) => {
	const url = new URL(event.request.url);
	if (event.request.method !== "GET" || url.pathname.startsWith("/api/") || url.searchParams.has("token")) {
		return;
	}
	// 網路優先，失敗才用快取
	event.respondWith(
		fetch(event.request)
			.then((response) => {
				if (!response.ok) {
					return response;
				}
				const copy = response.clone();
				caches.open(CACHE_NAME).then((cache) => cache.put(event.request, copy));
				return response;
			})
			.catch(() => caches.match(event.request))
	);
});
