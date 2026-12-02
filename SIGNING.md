# 簽章與公證

目前的發佈是**未簽章**的：
- Windows：SmartScreen 會顯示「不明的發行者」
- macOS：首次開啟需右鍵 →「打開」，否則 Gatekeeper 直接阻擋

`release.yml` 已經接好簽章流程，只要在 GitHub repo → Settings → Secrets and variables →
Actions 加入下列 secrets，下一次 push `v*` tag 就會自動簽章；缺少任何一項時會退回未簽章建置
（不會失敗）。

## Windows Authenticode

| Secret | 內容 |
| --- | --- |
| `WINDOWS_CERT_PFX_BASE64` | `.pfx` 的 Base64 |
| `WINDOWS_CERT_PASSWORD` | `.pfx` 密碼 |
| `WINDOWS_CERT_THUMBPRINT` | 憑證指紋（去掉空白），用來寫入 Tauri 的 signing config |

產生 Base64：

```powershell
[Convert]::ToBase64String([IO.File]::ReadAllBytes("cert.pfx"))
```

取得指紋：

```powershell
(Get-PfxCertificate cert.pfx).Thumbprint
```

OV 憑證仍會有一段 SmartScreen 信譽累積期；EV 憑證可立即消除警告，但價格較高。

## macOS 簽章與公證

| Secret | 內容 |
| --- | --- |
| `APPLE_CERTIFICATE` | Developer ID Application `.p12` 的 Base64 |
| `APPLE_CERTIFICATE_PASSWORD` | `.p12` 密碼 |
| `APPLE_SIGNING_IDENTITY` | 例如 `Developer ID Application: Name (TEAMID)` |
| `APPLE_ID` | Apple ID 信箱 |
| `APPLE_PASSWORD` | App-specific password |
| `APPLE_TEAM_ID` | Team ID |

## 發佈前檢查

1. 兩個 macOS 架構都會產出 dmg（`macos-13` = x64、`macos-latest` = arm64）。
2. Windows 安裝檔在簽章後可用 `Get-AuthenticodeSignature` 檢查：
   ```powershell
   Get-AuthenticodeSignature my_disk_0.1.0_x64-setup.exe | Format-List Status, SignerCertificate
   ```
3. macOS 可用 `spctl --assess --type open --verbose` 驗證公證結果。

## 尚未接上的部分

- **Tauri updater**：需要 `tauri-plugin-updater` 與一組簽章金鑰
  （`npx tauri signer generate`）。金鑰必須放在 secrets，且 `tauri.conf.json` 的
  `plugins.updater.pubkey` 要與之對應；目前刻意不啟用，避免發佈無法更新的版本。
- **Apple universal binary**：目前是兩個獨立 dmg；若要單一 universal 檔，可在
  `macos-latest` 上安裝兩個 Rust target 後用
  `npx tauri build --target universal-apple-darwin`。
