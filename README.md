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
- **Phone-friendly terminal.** Key row (Esc, Ctrl, Alt, Tab, quote, path separator, arrows), pinch to change the font size, drag to scroll history.
- **File transfer.** Type `uuu` in the shell to pick files and upload them to the current folder, `ddd <path>` to download a file or a folder (as zip). It opens the file picker of the screen you typed on.
- **Command history.** Typed commands are kept for 3 days by default (0 to 365, adjustable in the sidebar). Lines that look like secrets (password, token, api key) are never saved.
- **Your own shell, native.** It is the real shell, not an emulation. On PowerShell the syntax colors come from PSReadLine itself, in a soft pastel theme, and nothing is written to your profile.
- **Traditional Chinese and English.**

### File transfer

Two commands typed in the shell, like `rz` and `sz`, but they open a real file picker:

- **`uuu`** (upload): opens the file picker of the screen you typed it on. On the phone that is the system picker, on the PC window it is File Explorer. On the phone, after you pick files the command line becomes `uuu name1 name2`, and Enter uploads them. The files are saved in the shell's current folder. A taken name becomes `name (1).ext`, nothing is overwritten.
- **`ddd <path>...`** (download): on the phone, the file is downloaded. A folder, or several items, come as one zip. In the PC window, File Explorer shows the item.

It answers on the screen where you typed the command, so typing on the phone never opens a dialog on the PC. Uploads are limited to 2 GB each. The commands see the same files as your shell, so there is no extra folder to set up.

How it stays safe: the commands only print a private message with a secret code made for that shell. The app checks the code, removes the message from the screen, and gives the screen a short-lived token. The page never sees or sends a path, so a web page or a stray program cannot pick a file by itself. Details: [SECURITY.md](SECURITY.md).

Limits: PowerShell on Windows, and bash or zsh on macOS and Linux. Inside `tmux`, the commands do not reach the app. Other accounts opened with `su -` do not have the commands.

### How it compares

|                                          | pocket7erm                                                                                                                           | OpenSSH + sftp                    | ttyd                                            | GoTTY                                               |
| ---------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------- | ----------------------------------------------- | --------------------------------------------------- |
| Shell keeps running after you disconnect | Yes, one per user                                                                                                                    | Only with tmux or screen          | Not stated in its README                        | No, a new process per client (README suggests tmux) |
| Login                                    | Tailscale identity only, no password                                                                                                 | Keys or password                  | Basic auth or a proxy header                    | Basic auth, off by default                          |
| Open port on the PC                      | None, `127.0.0.1` only behind `tailscale serve`                                                                                      | sshd port                         | A port you choose                               | A port you choose                                   |
| HTTPS                                    | Yes, from `tailscale serve`                                                                                                          | SSH is encrypted                  | Opt-in                                          | Opt-in, plain by default                            |
| File transfer                            | Built in: `uuu` and `ddd` open a file picker                                                                                         | `scp` and `sftp`, whole account   | ZMODEM or trzsz, needs those tools in the shell | None listed                                         |
| Phone client                             | Browser page with a key row (Esc, Ctrl, Alt, arrows)                                                                                 | An SSH app                        | Browser                                         | Browser                                             |
| Where it is weaker                       | Needs Tailscale on the PC and the phone, PC must be on, `uuu` and `ddd` only on PowerShell, bash and zsh, no installer signature yet | Needs an SSH server and key setup | You secure it yourself                          | You secure it yourself                              |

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

Anyone who passes the Tailscale identity check can run any command on your PC, and move files in and out of the PC. Never sign in to Tailscale with a shared account. Details and how to report a problem: [SECURITY.md](SECURITY.md).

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
- **適合手機的終端機。** 功能鍵列（Esc、Ctrl、Alt、Tab、引號、路徑分隔、方向鍵）、雙指改字體大小、拖曳捲動歷史。
- **檔案傳輸。** 在 shell 輸入 `uuu` 選檔案上傳到目前資料夾，輸入 `ddd <路徑>` 下載檔案或資料夾（打成 zip）。會開你輸入指令那個畫面的檔案選擇器。
- **指令紀錄。** 打過的指令預設保留 3 天（0 到 365，可在側邊欄調整）。看起來像密碼的行（password、token、api key）一律不存。
- **用你自己的 shell，原生的。** 是真的 shell，不是模擬。PowerShell 的語法顏色由 PSReadLine 自己處理，套柔和粉彩主題，不會改你的 profile。
- **繁體中文與英文。**

### 檔案傳輸

在 shell 輸入兩個指令，像 `rz` 與 `sz`，但會開真正的檔案選擇器：

- **`uuu`**（上傳）：在你輸入指令的那個畫面開檔案選擇器。手機是系統選擇器，電腦視窗是檔案總管。在手機上，選好檔案後命令列會變成 `uuu 檔名1 檔名2`，按 Enter 才上傳。檔案存到 shell 目前所在的資料夾。名稱被占用會變成 `名稱 (1).副檔名`，不會覆蓋。
- **`ddd <路徑>...`**（下載）：在手機上就下載。資料夾或多個項目會打成一個 zip。在電腦視窗則是用檔案總管顯示該項目。

指令只在你輸入的那個畫面回應，所以在手機輸入不會在電腦跳出視窗。單檔上傳上限 2 GB。指令看到的檔案跟你的 shell 一樣，不用另外設定資料夾。

怎麼保持安全：指令只會印出一段私有訊息，裡面帶只屬於那個 shell 的暗號。程式檢查暗號、把訊息從畫面拿掉，再給畫面一個短時效的 token。網頁從頭到尾看不到也送不出路徑，所以網頁或不相干的程式無法自己挑檔案。細節見 [SECURITY.md](SECURITY.md)。

限制：Windows 的 PowerShell，以及 macOS 與 Linux 的 bash、zsh。在 `tmux` 裡，指令傳不到程式。用 `su -` 開的其他帳號沒有這兩個指令。

### 跟其他工具比

|                     | pocket7erm                                                                                        | OpenSSH + sftp            | ttyd                                  | GoTTY                                        |
| ------------------- | ------------------------------------------------------------------------------------------------- | ------------------------- | ------------------------------------- | -------------------------------------------- |
| 斷線後 shell 繼續跑 | 會，每個使用者一個                                                                                | 要搭配 tmux 或 screen     | 它的 README 沒寫                      | 不會，每個連線開新程序（README 建議用 tmux） |
| 登入方式            | 只認 Tailscale 帳號，沒有密碼                                                                     | 金鑰或密碼                | Basic 驗證或代理標頭                  | Basic 驗證，預設關閉                         |
| 電腦上開的連接埠    | 沒有，只聽 `127.0.0.1`，由 `tailscale serve` 轉                                                   | sshd 的連接埠             | 你指定的連接埠                        | 你指定的連接埠                               |
| HTTPS               | 有，由 `tailscale serve` 提供                                                                     | SSH 本身加密              | 要自己開                              | 要自己開，預設明文                           |
| 檔案傳輸            | 內建：`uuu` 與 `ddd` 開檔案選擇器                                                                 | `scp` 與 `sftp`，整個帳號 | ZMODEM 或 trzsz，shell 裡要裝對應工具 | 沒有列出                                     |
| 手機端              | 瀏覽器頁面，有功能鍵列（Esc、Ctrl、Alt、方向鍵）                                                  | 要裝 SSH App              | 瀏覽器                                | 瀏覽器                                       |
| 比較弱的地方        | 電腦與手機都要 Tailscale、電腦要開著、`uuu` 與 `ddd` 只支援 PowerShell、bash、zsh、安裝檔還沒簽章 | 要有 SSH 伺服器與金鑰設定 | 安全要自己處理                        | 安全要自己處理                               |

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

通過 Tailscale 身分檢查的人，能在你的電腦執行任何指令，也能把檔案傳進或傳出這台電腦。不要用共用的帳號登入 Tailscale。細節與回報問題的方式見 [SECURITY.md](SECURITY.md)。

### 建置

Rust 1.96 與 Tauri 2。在專案根目錄執行 `cargo test`，再 `cargo tauri build`。

### 授權

MIT，見 [LICENSE](LICENSE)。內附的字體與函式庫維持各自授權：[THIRD_PARTY.md](THIRD_PARTY.md)。
