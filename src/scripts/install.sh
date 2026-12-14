#!/usr/bin/env bash
# macOS 與 Linux 安裝腳本：先貼上發布頁附的 SHA256，和安裝檔實際算出來的相符才會執行安裝。
# macOS and Linux installer: paste the SHA256 published with the file; the installer only runs if it matches.
#
# 用法 / Usage:
#   ./install.sh ./pocket7erm_0.1.0_amd64.AppImage
#   加上 --verify-only 只比對，不執行安裝檔 / add --verify-only to check without running.

set -euo pipefail

say() {
	printf '%s / %s\n' "$1" "$2"
}

verify_only=0
installer=""
for argument in "$@"; do
	if [ "$argument" = "--verify-only" ]; then
		verify_only=1
	else
		installer="$argument"
	fi
done

if [ -z "$installer" ] || [ ! -f "$installer" ]; then
	say "找不到安裝檔，用法：./install.sh <安裝檔> [--verify-only]" "Installer not found. Usage: ./install.sh <file> [--verify-only]"
	exit 2
fi

case "$installer" in
	*.AppImage | *.deb | *.dmg) ;;
	*)
		say "只支援 .AppImage、.deb、.dmg" "Only .AppImage, .deb and .dmg are supported"
		exit 2
		;;
esac

if command -v sha256sum >/dev/null 2>&1; then
	actual="$(sha256sum "$installer" | cut -d ' ' -f 1)"
elif command -v shasum >/dev/null 2>&1; then
	actual="$(shasum -a 256 "$installer" | cut -d ' ' -f 1)"
else
	say "找不到 sha256sum 或 shasum" "Neither sha256sum nor shasum was found"
	exit 2
fi
actual="$(printf '%s' "$actual" | tr 'A-F' 'a-f')"

say "檔案：$installer" "File: $installer"
say "請貼上發布頁附的 SHA256（64 個十六進位字元）" "Paste the SHA256 published with this file (64 hex characters)"
printf 'SHA256: '
read -r typed
typed="$(printf '%s' "$typed" | tr -d '[:space:]' | tr 'A-F' 'a-f')"

if ! printf '%s' "$typed" | grep -Eq '^[0-9a-f]{64}$'; then
	say "格式不對，不是 64 個十六進位字元。不執行安裝。" "Wrong format, not 64 hex characters. Not installing."
	exit 1
fi

if [ "$typed" != "$actual" ]; then
	say "SHA256 不相符，檔案可能被改過或下載不完整。不執行安裝。" "SHA256 does not match; the file may be altered or incomplete. Not installing."
	echo "  貼上的 / pasted : $typed"
	echo "  實際的 / actual : $actual"
	exit 1
fi

say "SHA256 相符。" "SHA256 matches."
if [ "$verify_only" -eq 1 ]; then
	exit 0
fi

case "$installer" in
	*.AppImage)
		chmod +x "$installer"
		"$installer"
		;;
	*.deb)
		sudo dpkg -i "$installer"
		;;
	*.dmg)
		open "$installer"
		;;
esac
