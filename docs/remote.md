# Remote access / 遠端連線

[English](#english) · [繁體中文](#繁體中文)

## English

Use your phone to run a shell on your PC, like a simple SSH. It needs Tailscale on both devices, signed in to the same account.

1. On the PC, open pocket7erm, open the sidebar, and press **Install Tailscale** in the Remote row.
2. When Tailscale asks you to sign in, choose **Sign in with Google**. It takes a few seconds.
3. After signing in, close the Tailscale window, but do not quit its tray icon. It keeps running in the tray.
4. On the phone, install the Tailscale app and sign in with the **same Google account**.
5. On the PC, turn the Remote switch on. A link and a QR code appear.
6. On the phone, scan the QR code. The PC shell opens in the browser.

Safety:

- Remote is off every time the app starts. Turn it on only when you need it.
- Only the Tailscale account that owns this PC can connect. Everything runs over HTTPS.
- Anyone who gets in can run any command on this PC. Never sign in to Tailscale with an account you share.

Does Tailscale on the phone affect my other apps?

- Normal internet traffic from other apps goes straight out as before. Only traffic to your own devices goes through Tailscale, unless you pick an **exit node**. Do not pick one.
- A phone allows only one VPN at a time. If you use another VPN app, it and Tailscale cannot be on together. Turn one off.
- The link works because Tailscale gives your phone a name server for `*.ts.net` names. Keep **Use Tailscale DNS settings** on, or the link will not open.
- Simplest habit: turn Tailscale on in the phone app only when you use pocket7erm, and off afterwards.
- Android: if other apps (for example Discord) get stuck while Tailscale is on, use **App split tunneling**. Open it in the Tailscale app, tap the three dots at the top right, and choose **Switch to including**. The menu then reads **Switch to excluding**. Tick only your browser (for example Chrome). Only the browser goes through Tailscale, and every other app stays on the normal network.

## 繁體中文

用手機對電腦的 shell 下指令，像簡易版 SSH。電腦與手機都要裝 Tailscale，並登入同一個帳號。

1. 電腦開 pocket7erm，打開側邊欄，在「遠端」列按「安裝 Tailscale」。
2. Tailscale 要你登入時，選「使用 Google 登入」，幾秒就好。
3. 登入完成後，關掉 Tailscale 的視窗，但不要結束它的系統匣圖示。它會繼續在系統匣執行。
4. 手機安裝 Tailscale App，用**同一個 Google 帳號**登入。
5. 電腦把「遠端」開關打開，會出現連結與 QR Code。
6. 手機掃 QR Code，瀏覽器就會開啟電腦的 shell。

安全：

- 每次啟動程式，遠端都是關閉的。需要時才打開。
- 只有擁有這台電腦的 Tailscale 帳號能連，全程走 HTTPS。
- 連進來的人能在這台電腦執行任何指令。不要用共用的帳號登入 Tailscale。

手機開 Tailscale 會影響其他 App 嗎？

- 其他 App 的一般上網流量照舊直接出去。只有連到你自己裝置的流量才走 Tailscale，除非你選了**出口節點（exit node）**。請不要選。
- 手機同一時間只能開一個 VPN。如果你另外用別的 VPN App，它和 Tailscale 不能同時開，要關掉其中一個。
- 連結能開，是因為 Tailscale 替手機提供 `*.ts.net` 名稱的解析。請讓**使用 Tailscale DNS 設定**保持開啟，否則連結打不開。
- 最簡單的習慣：只在要用 pocket7erm 時才在手機的 Tailscale App 開啟，用完關掉。
- Android：開著 Tailscale 時，其他 App（例如 Discord）被卡住，請用 **App split tunneling**（應用程式分流）。在 Tailscale App 裡打開它，點右上角三個點，選 **Switch to including**。之後選單會變成 **Switch to excluding**。只勾選你的瀏覽器（例如 Chrome）。只有瀏覽器走 Tailscale，其他 App 維持一般網路。
