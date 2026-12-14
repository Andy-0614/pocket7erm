# Remote access / 遠端連線

[English](#english) · [繁體中文](#繁體中文)

## English

Use your phone to run PowerShell on your PC, like a simple SSH. It needs Tailscale on both devices, signed in to the same account.

1. On the PC, open pocket7erm, open the sidebar, and press **Install Tailscale** in the Remote row.
2. When Tailscale asks you to sign in, choose **Sign in with Google**. It takes a few seconds.
3. After signing in, close every Tailscale window. It keeps running in the tray.
4. On the phone, install the Tailscale app and sign in with the **same Google account**.
5. On the PC, turn the Remote switch on. A link and a QR code appear.
6. On the phone, scan the QR code. The PC shell opens in the browser.

Safety:

- Remote is off every time the app starts. Turn it on only when you need it.
- Only the Tailscale account that owns this PC can connect. Everything runs over HTTPS.
- Anyone who gets in can run any command on this PC. Never sign in to Tailscale with an account you share.

## 繁體中文

用手機對電腦的 PowerShell 下指令，像簡易版 SSH。電腦與手機都要裝 Tailscale，並登入同一個帳號。

1. 電腦開 pocket7erm，打開側邊欄，在「遠端」列按「安裝 Tailscale」。
2. Tailscale 要你登入時，選「使用 Google 登入」，幾秒就好。
3. 登入完成後，把 Tailscale 的視窗全部關掉。它會繼續在系統匣執行。
4. 手機安裝 Tailscale App，用**同一個 Google 帳號**登入。
5. 電腦把「遠端」開關打開，會出現連結與 QR Code。
6. 手機掃 QR Code，瀏覽器就會開啟電腦的 shell。

安全：

- 每次啟動程式，遠端都是關閉的。需要時才打開。
- 只有擁有這台電腦的 Tailscale 帳號能連，全程走 HTTPS。
- 連進來的人能在這台電腦執行任何指令。不要用共用的帳號登入 Tailscale。
