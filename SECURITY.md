# Security / 資安

[English](#english) · [繁體中文](#繁體中文)

## English

### Design

- The app listens only on `127.0.0.1` with a random port. The only way in from outside is `tailscale serve` over HTTPS.
- Every request must carry the Tailscale identity header and match the owner of this PC. The owner login is compared in constant time and kept only in memory, as a salted SHA-256 hash.
- The Host header and the WebSocket Origin must match the Tailscale name of this PC.
- Every response sends CSP, HSTS, `no-store`, `nosniff`, `X-Frame-Options: DENY` and `no-referrer`.
- Remote access is off at every start. Turning it off stops `tailscale serve`, and stops Tailscale too if this app started it.
- Command history never stores lines that look like secrets.
- File transfer by `uuu` and `ddd` never takes a path from a screen. The commands print a private message with a secret code made for that shell (kept only in memory and in that shell's environment). The app checks the code, removes the message from the output, and hands the screen a 128-bit random token that works for 10 minutes. Only the shell decides which folder and which files a token stands for.
- A token only works for the kind of request it was made for, and every route behind it still needs the owner identity and the right Host. Uploading also needs the page's own Origin and a custom header, so another website cannot make the owner's browser upload.
- Uploaded file names must be one plain name (no `..`, `/`, `\\`, `:`, no reserved Windows names). Uploads never overwrite, are written to a temporary file first, and stop at 2 GB. Links are left out of zips.

### What this does not protect against

Remote access gives a full shell, which includes moving any file the account can reach. Anyone who controls the Tailscale account that owns this PC, or any device signed in to it, can run any command on the PC. Use your own account, turn on two-step verification, and turn Remote off when you do not need it.

### Report a problem

Please open a private report with GitHub's **Report a vulnerability** button on the Security tab of this repository. Do not post details in a public issue. This is a personal project; I will answer when I can.

## 繁體中文

### 設計

- 程式只聽 `127.0.0.1` 的隨機連接埠。從外面進來的唯一路徑是 `tailscale serve` 的 HTTPS。
- 每個請求都要帶 Tailscale 身分標頭，且必須是這台電腦的擁有者。擁有者帳號用固定時間比對，只存在記憶體，並以加鹽 SHA-256 雜湊保存。
- Host 標頭與 WebSocket Origin 必須符合這台電腦的 Tailscale 名稱。
- 每個回應都送 CSP、HSTS、`no-store`、`nosniff`、`X-Frame-Options: DENY`、`no-referrer`。
- 每次啟動遠端都是關的。關閉時會停掉 `tailscale serve`，若 Tailscale 是本程式啟動的，也一併停掉。
- 指令紀錄不會存看起來像密碼的行。
- `uuu` 與 `ddd` 傳檔時，畫面從不提供路徑。指令印出一段私有訊息，帶只屬於那個 shell 的暗號（只存在記憶體與那個 shell 的環境變數）。程式檢查暗號、把訊息從輸出拿掉，再給畫面一個 128 位元隨機 token，10 分鐘有效。token 代表哪個資料夾、哪些檔案，只由 shell 決定。
- token 只能用在它被發出時的那一種請求，後面每個路由仍要擁有者身分與正確的 Host。上傳還要帶本頁自己的 Origin 與自訂標頭，別的網站無法叫擁有者的瀏覽器上傳。
- 上傳的檔名必須是單純的一個名稱（不能有 `..`、`/`、`\\`、`:`，也不能是 Windows 保留名稱）。上傳不會覆蓋、先寫到暫存檔、單檔上限 2 GB。zip 不收連結。

### 無法防範的事

遠端給的是完整的 shell，也就能搬動這個帳號碰得到的任何檔案。能控制這台電腦所屬 Tailscale 帳號的人，或任何登入該帳號的裝置，都能在電腦上執行任何指令。請用自己的帳號、開啟兩步驟驗證，不需要時關掉遠端。

### 回報問題

請在本 repo 的 Security 分頁按 **Report a vulnerability** 私下回報，不要把細節貼在公開 issue。這是個人專案，我有空就會回覆。
