# pocket7erm

![pocket7erm: your PC's shell, in your pocket](docs/images/social_preview.png)

[English](#english) · [繁體中文](#繁體中文)

## English

A small Windows tray app that gives your PC a persistent shell (PowerShell on Windows, bash or zsh on Linux and macOS) you can also open from your own phone, like a simple SSH. Each person runs it on their own PC and uses it only from their own phone.

![pocket7erm window with the sidebar open](docs/images/window_sidebar_en.png)

### Features

- **Persistent shells.** One shell per user name. Close the window or lose the connection and the shell keeps running; reconnect and the screen comes back.
- **Phone access through Tailscale.** The app listens only on `127.0.0.1`. `tailscale serve` adds HTTPS. Only the Tailscale account that owns the PC gets in. No token, no password, no open port. Scan the QR code in the sidebar to connect.
- **Off by default.** Remote access is off every time the app starts.
- **Real terminal.** Full-screen programs like vim and nano work, on the desktop and on the phone.
- **Phone-friendly terminal.** Key row (Esc, Ctrl, Alt, Fn, arrows), pinch to change the font size, drag to scroll history.
- **File transfer.** Browse, upload, download, make folders, rename and delete from the phone, like a small sftp. It is fenced into one folder on the PC (default `Downloads/pocket7erm`), so the phone cannot reach anything else.
- **Command history.** Typed commands are kept for 3 days by default (0 to 365, adjustable in the sidebar). Lines that look like secrets (password, token, api key) are never saved.
- **Your own shell, native.** It is the real shell, not an emulation. On PowerShell the syntax colors come from PSReadLine itself, in a soft pastel theme, and nothing is written to your profile.
- **Traditional Chinese and English.**

### File transfer

Tap the folder button at the top right of the phone page. The panel works like a small sftp:

- **Browse** folders, **download** a file by tapping it.
- **Upload** one or more files from the phone. A name that is taken becomes `name (1).ext`, nothing is overwritten.
- **Make folders**, **rename**, and **delete** files or empty folders.

Everything happens inside one folder on the PC: `Downloads/pocket7erm` in your home folder, or the folder you set as `transfer_dir` in the config file. Paths with `..`, drive letters or links that lead outside are refused. Uploads are limited to 2 GB each. It uses the same Tailscale identity check as the terminal, and changes also need the page's own origin, so another website cannot drive your browser.

### How it compares

|                                          | pocket7erm                                                                                                   | OpenSSH + sftp                    | ttyd                                            | GoTTY                                               |
| ---------------------------------------- | ------------------------------------------------------------------------------------------------------------ | --------------------------------- | ----------------------------------------------- | --------------------------------------------------- |
| Shell keeps running after you disconnect | Yes, one per user                                                                                            | Only with tmux or screen          | Not stated in its README                        | No, a new process per client (README suggests tmux) |
| Login                                    | Tailscale identity only, no password                                                                         | Keys or password                  | Basic auth or a proxy header                    | Basic auth, off by default                          |
| Open port on the PC                      | None, `127.0.0.1` only behind `tailscale serve`                                                              | sshd port                         | A port you choose                               | A port you choose                                   |
| HTTPS                                    | Yes, from `tailscale serve`                                                                                  | SSH is encrypted                  | Opt-in                                          | Opt-in, plain by default                            |
| File transfer                            | Built in, fenced into one folder                                                                             | `scp` and `sftp`, whole account   | ZMODEM or trzsz, needs those tools in the shell | None listed                                         |
| Phone client                             | Browser page with a key row (Esc, Ctrl, Alt, arrows)                                                         | An SSH app                        | Browser                                         | Browser                                             |
| Where it is weaker                       | Needs Tailscale on the PC and the phone, PC must be on, files only in one folder, no installer signature yet | Needs an SSH server and key setup | You secure it yourself                          | You secure it yourself                              |

Compared from each project's own README and docs, December 2026. OpenSSH and ttyd are older and more widely tested. Pick them if you do not want Tailscale.

### Install

1. Download the installer from [Releases](../../releases/latest).
2. Check it against `SHA256SUMS.txt` (see [docs/install.md](docs/install.md)).
3. For phone access, follow [docs/remote.md](docs/remote.md).

### Port and system tray

- The forwarding port defaults to `18080`. If it is taken, a banner appears with a box to pick another port (or a free one) and it rebinds at once, no restart. You can also change it in the sidebar under "Forwarding port".
- **Linux:** the tray icon needs a session bus and, on GNOME, the AppIndicator extension. Without them the app still starts and just uses its window; closing the window then quits. Start with `pocket7erm --no-tray` to skip the tray on purpose. A window left open is always a way to reach the app.

### Requirements

- **Desktop use needs nothing else.** The terminal works on its own.
- **File transfer needs remote access on**, and uses the same Tailscale setup.
- **Phone access needs Tailscale on both the PC and the phone.** The phone must install the Tailscale app and stay signed in while you use it. Turn it off when you do not need it. This is the main inconvenience today.
- **Planned:** a way to reach the PC from a phone without installing Tailscale on the phone. Not available yet.

### Safety

Anyone who passes the Tailscale identity check can run any command on your PC, and read, replace or delete anything in the transfer folder. Never sign in to Tailscale with a shared account. Details and how to report a problem: [SECURITY.md](SECURITY.md).

### Build

Rust 1.96 and Tauri 2. From the project root: `cargo test`, then `cargo tauri build`.

### License

MIT, see [LICENSE](LICENSE). Bundled fonts and libraries keep their own licenses: [THIRD_PARTY.md](THIRD_PARTY.md).

## 繁體中文

放在系統匣的 Windows 小程式，讓你的電腦有一個常駐的 shell（Windows 是 PowerShell，Linux 與 macOS 是 bash 或 zsh），也能用自己的手機打開，像簡易版 SSH。每個人在自己的電腦上執行，只用自己的手機連。

![pocket7erm 視窗與側邊欄](docs/images/window_sidebar_zh.png)

### 功能

- **常駐 shell。** 每個使用者名稱一個 shell。關視窗或斷線後 shell 繼續跑，重新連上畫面會回來。
- **經 Tailscale 用手機連。** 程式只聽 `127.0.0.1`，由 `tailscale serve` 提供 HTTPS。只有擁有這台電腦的 Tailscale 帳號能進，沒有 token、沒有密碼、不開對外連接埠。掃側邊欄的 QR Code 就能連。
- **預設關閉。** 每次啟動程式，遠端都是關的。
- **真的終端機。** vim、nano 這類全螢幕程式都能用，桌面和手機都一樣。
- **適合手機的終端機。** 功能鍵列（Esc、Ctrl、Alt、Fn、方向鍵）、雙指改字體大小、拖曳捲動歷史。
- **檔案傳輸。** 在手機上瀏覽、上傳、下載、建資料夾、改名、刪除，像小型 sftp。關在電腦上的一個資料夾裡（預設 `Downloads/pocket7erm`），手機碰不到別的地方。
- **指令紀錄。** 打過的指令預設保留 3 天（0 到 365，可在側邊欄調整）。看起來像密碼的行（password、token、api key）一律不存。
- **用你自己的 shell，原生的。** 是真的 shell，不是模擬。PowerShell 的語法顏色由 PSReadLine 自己處理，套柔和粉彩主題，不會改你的 profile。
- **繁體中文與英文。**

### 檔案傳輸

點手機頁面右上角的資料夾按鈕。面板像小型 sftp：

- **瀏覽**資料夾，點檔案就**下載**。
- 從手機**上傳**一個或多個檔案。名稱被占用會變成 `名稱 (1).副檔名`，不會覆蓋。
- **建資料夾**、**改名**、**刪除**檔案或空資料夾。

所有動作都只在電腦上的一個資料夾裡：家目錄的 `Downloads/pocket7erm`，或你在設定檔 `transfer_dir` 指定的資料夾。含 `..`、磁碟代號、或連結指到外面的路徑一律拒絕。單檔上傳上限 2 GB。身分檢查與終端機相同（Tailscale 帳號），會改動的操作還要帶本頁自己的來源，別的網站無法操縱你的瀏覽器。

### 跟其他工具比

|                     | pocket7erm                                                                 | OpenSSH + sftp            | ttyd                                  | GoTTY                                        |
| ------------------- | -------------------------------------------------------------------------- | ------------------------- | ------------------------------------- | -------------------------------------------- |
| 斷線後 shell 繼續跑 | 會，每個使用者一個                                                         | 要搭配 tmux 或 screen     | 它的 README 沒寫                      | 不會，每個連線開新程序（README 建議用 tmux） |
| 登入方式            | 只認 Tailscale 帳號，沒有密碼                                              | 金鑰或密碼                | Basic 驗證或代理標頭                  | Basic 驗證，預設關閉                         |
| 電腦上開的連接埠    | 沒有，只聽 `127.0.0.1`，由 `tailscale serve` 轉                            | sshd 的連接埠             | 你指定的連接埠                        | 你指定的連接埠                               |
| HTTPS               | 有，由 `tailscale serve` 提供                                              | SSH 本身加密              | 要自己開                              | 要自己開，預設明文                           |
| 檔案傳輸            | 內建，關在一個資料夾                                                       | `scp` 與 `sftp`，整個帳號 | ZMODEM 或 trzsz，shell 裡要裝對應工具 | 沒有列出                                     |
| 手機端              | 瀏覽器頁面，有功能鍵列（Esc、Ctrl、Alt、方向鍵）                           | 要裝 SSH App              | 瀏覽器                                | 瀏覽器                                       |
| 比較弱的地方        | 電腦與手機都要 Tailscale、電腦要開著、檔案只能在一個資料夾、安裝檔還沒簽章 | 要有 SSH 伺服器與金鑰設定 | 安全要自己處理                        | 安全要自己處理                               |

依各專案自己的 README 與文件整理，2026 年 12 月。OpenSSH 與 ttyd 歷史更久、驗證更廣。不想用 Tailscale 就選它們。

### 安裝

1. 到 [Releases](../../releases/latest) 下載安裝檔。
2. 用 `SHA256SUMS.txt` 核對檔案（見 [docs/install.md](docs/install.md)）。
3. 要用手機連，照 [docs/remote.md](docs/remote.md) 設定。

### 端口與系統匣

- 轉發端口預設 `18080`。被占用時會出現橫幅，直接輸入別的端口（或按「自動挑空閒埠」），立刻重新綁定，不用重啟。也能在側邊欄「轉發端口」修改。
- **Linux：** 系統匣圖示需要 session bus，GNOME 還要裝 AppIndicator 擴充功能。沒有時程式照常啟動、只用視窗，關視窗就結束程式。想主動略過系統匣可用 `pocket7erm --no-tray` 啟動。

### 需求

- **只在電腦上用，不需要別的東西。** 終端機自己就能用。
- **檔案傳輸要先開遠端**，用的是同一套 Tailscale 設定。
- **用手機連，電腦和手機都要裝 Tailscale。** 手機要安裝 Tailscale App，使用期間要保持登入，不用時再關掉。這是目前最大的不便。
- **計畫中：** 手機不必安裝 Tailscale 也能連到電腦的方式。目前還沒有。

### 安全

通過 Tailscale 身分檢查的人，能在你的電腦執行任何指令，也能讀取、取代、刪除傳輸資料夾裡的所有檔案。不要用共用的帳號登入 Tailscale。細節與回報問題的方式見 [SECURITY.md](SECURITY.md)。

### 建置

Rust 1.96 與 Tauri 2。在專案根目錄執行 `cargo test`，再 `cargo tauri build`。

### 授權

MIT，見 [LICENSE](LICENSE)。內附的字體與函式庫維持各自授權：[THIRD_PARTY.md](THIRD_PARTY.md)。
