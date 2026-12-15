# Architecture / 架構

[English](#english) · [繁體中文](#繁體中文)

## English

Tech stack: Rust 1.96, Tauri 2, tokio, axum 0.8, portable-pty, xterm.js 6, plain JavaScript (no build step).

Layout (see `CONTRIBUTING.md` for the rules):

| Path        | What it holds                                                                                                               |
| ----------- | --------------------------------------------------------------------------------------------------------------------------- |
| `src/core/` | Logic only, no window or Tauri code: config, state, shells (`terminal`, `hub`), history, Tailscale and remote access checks |
| `src/ui/`   | Window, tray, Tauri commands, and the local HTTP server for the phone page                                                  |
| `web/`      | The window and the phone page (HTML, CSS, JavaScript, fonts, brand files)                                                   |
| `assets/`   | Source files of the app icon                                                                                                |
| `icons/`    | App icons in every size and format                                                                                          |
| `docs/`     | Guides: install, remote access, this page                                                                                   |

How it works:

1. Every shell runs in a real terminal (ConPTY on Windows, a system pty on macOS and Linux), so vim, nano and other full-screen programs work.
2. `hub` keeps one shell per user name alive. The window and the phone page attach to the same shell and see the same screen.
3. Remote access: the app listens only on `127.0.0.1`. `tailscale serve` adds HTTPS. Every request must carry the Tailscale identity header of the PC's owner. Off at every start. See `SECURITY.md`.
4. PowerShell starts with `-NoProfile`: your own profile is not loaded, so the look is the same on every machine and comes from this app. Themes, if any, are added by this app.
5. Other accounts: on macOS and Linux the shell is `su -` in a real terminal. On Windows other accounts are not supported.

## 繁體中文

技術棧：Rust 1.96、Tauri 2、tokio、axum 0.8、portable-pty、xterm.js 6、原生 JavaScript（沒有建置步驟）。

結構（規則見 `CONTRIBUTING.md`）：

| 路徑        | 內容                                                                                                          |
| ----------- | ------------------------------------------------------------------------------------------------------------- |
| `src/core/` | 只放邏輯，沒有視窗與 Tauri 程式碼：設定、狀態、shell（`terminal`、`hub`）、指令紀錄、Tailscale 與遠端連線檢查 |
| `src/ui/`   | 視窗、系統匣、Tauri 指令，以及給手機頁面用的本機 HTTP 伺服器                                                  |
| `web/`      | 視窗與手機頁面（HTML、CSS、JavaScript、字體、品牌檔）                                                         |
| `assets/`   | App 圖示的原始檔                                                                                              |
| `icons/`    | 各尺寸與格式的 App 圖示                                                                                       |
| `docs/`     | 說明文件：安裝、遠端連線、本頁                                                                                |

運作方式：

1. 每個 shell 都跑在真的終端機裡（Windows 是 ConPTY，macOS 與 Linux 是系統 pty），所以 vim、nano 這類全螢幕程式都能用。
2. `hub` 讓每個使用者名稱各有一個一直活著的 shell。視窗與手機頁面接到同一個 shell，看到同一個畫面。
3. 遠端連線：程式只聽 `127.0.0.1`，由 `tailscale serve` 提供 HTTPS。每個請求都要帶這台電腦擁有者的 Tailscale 身分標頭。每次啟動都是關的。見 `SECURITY.md`。
4. PowerShell 以 `-NoProfile` 啟動：不載入你自己的 profile，外觀在每台電腦都一致，由本程式決定。要有主題也是由本程式加上去。
5. 其他帳號：macOS 與 Linux 在真終端機裡用 `su -`。Windows 不支援其他帳號。
