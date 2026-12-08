# my_disk

跨平台磁碟管理工具（Windows / Linux / macOS）。設計、驗收條件與不可破壞行為見 [`DESIGN.md`](DESIGN.md)。

**目前進度：P1（唯讀統計與分析）核心**

```
crates/core/     掃描器（平行、可取消）、SQLite 索引、快照差異、路徑守門
crates/cli/      無 GUI 的 scan / top / dirs / diff / dupes / summary
src-tauri/       Tauri 2 桌面殼：command → core、scan://progress 事件
web/             React 19 + TS：Canvas Treemap + TanStack Virtual 表格 + 差異面板
```

## 用法

```powershell
cargo build --release

mydisk-cli.exe scan  D:\Projects --db index.db
mydisk-cli.exe top   --db index.db --limit 20      # 最大的檔案
mydisk-cli.exe dirs  --db index.db --limit 20      # 最大的目錄
mydisk-cli.exe summary --db index.db

# 重複檔案：先比大小，再比 64 KiB 前綴，最後才算整檔 blake3
mydisk-cli.exe dupes --db index.db --min-size 1048576

# 依賴與快取目錄預設不看（node_modules/.git/target/dist/__pycache__…）
# 要看全部：--no-default-excludes；額外排除：--exclude a,b

# 每組留一份，其餘移到回收桶（預設 dry-run，看清單後加 --apply）
mydisk-cli.exe dupes --db index.db --min-size 1048576 --keep oldest
mydisk-cli.exe dupes --db index.db --min-size 1048576 --keep oldest --apply

# 再掃一次之後：這週長大了多少
mydisk-cli.exe diff --db index.db
```

`diff` 會輸出淨變化、新增／刪除／變大／變小的檔案數與位元組，以及各類別變化最大的檔案。

## 設計要點

- **唯讀**：P1 版本沒有任何刪除 API（`cargo test` 會驗證）。
- **可取消**：中途取消會保留已掃結果並標記 `cancelled`。
- **不中斷**：無權限目錄計入 `skipped`，不影響整趟掃描。
- **不跟隨 symlink**：避免無限迴圈與跨卷逃逸。
- **路徑守門**：`guard::forbidden_reason` + `guard::ensure_within`（canonicalize 後再檢），未來刪除前會再檢查一次。
- **差異用 merge join**：兩份快照按路徑順序合併，記憶體不隨檔案數成長；只保留各類別前 N 名。
- **重複檔案三段過濾**：同大小分組 → 前 64 KiB hash → 整檔 blake3（串流，不吃記憶體）。
  只有真的可能是重複的檔案才會被完整讀一遍；桌面版與 CLI 共用同一份 `dupes` 實作。
- **hash 快取**：整檔 hash 以 `(路徑, 大小, mtime)` 存在索引裡，重掃時沒變的檔案
  直接命中（CLI 會顯示 `hash cache: N hit(s)`），實測第二次掃描 0 次重算。

## 驗證

```powershell
cargo test --workspace      # 16 個測試（核心、清理、差異）
cd web && npm test          # 3 個元件測試（掃描結果、清理確認、取消確認）
```

實測（release，Windows / NTFS）：

| 樣本 | 結果 |
| --- | --- |
| `signal-rmvc-chat`（593 檔） | 45 ms，與 `du -sb` 誤差 **0 bytes** |
| `my_ccsw`（12,945 檔 / 4.0 GB） | 2.05 s → **0.64–0.77 s（約 20,000 檔/秒）** |
| `my_ccsw/src-tauri/target`（6,937 檔 / 3.9 GB） | 412 ms（≈16,800 檔/秒） |

掃描現在是**每檔一次 stat 的成本**主導：整趟單一交易 + 多列 INSERT + 目錄不再多打
`metadata()`（合計比最初快約 3 倍）。再加執行緒（24/48/96）沒有明顯效果，這也印證了
瓶頸是系統呼叫而非 CPU。要再往上需要 Windows 專用的 walker（`FindFirstFileW` 的
`WIN32_FIND_DATA` 已含大小與時間，可完全省掉 stat）。

## 打包

```powershell
npm install          # 取得 Tauri CLI
npm run build        # tauri build → target/release/bundle/
```

Windows 產出 NSIS 安裝檔（`my_disk_0.1.2_x64-setup.exe`，約 1.8 MB；免安裝版為
`target/release/mydisk-app.exe`，約 4.7 MB）。Linux（AppImage/deb）與 macOS（dmg）由
`.github/workflows/release.yml` 在 push `v*` tag 時建置；目前未簽章，macOS 首次需右鍵開啟。

`.cargo/config.toml` 把 `RUST_MIN_STACK` 調大：release profile 的 fat LTO 會讓 rustc 在
Windows 上以 `STATUS_STACK_BUFFER_OVERRUN` 崩潰。

## 桌面版

```powershell
cd web && npm install
npm run dev            # 只開前端（瀏覽器，無 Tauri API）
cd .. && cargo run -p mydisk-app   # 開桌面 App（會先建置 web/dist）
```

前端功能：資料夾輸入或**原生資料夾選擇器**、掃描／取消、即時進度、Canvas Treemap 下鑽、
虛擬化檔案表格、最大檔案／最大目錄／兩次掃描差異、清理（回收桶或永久刪除）、
**主題（跟隨系統／淺色／深色）**、**語言（繁中／簡中／英文，自動偵測系統語言）**、
在檔案總管中開啟目前資料夾。設定存在 `localStorage`。

## 已知落差

- 掃描吞吐約 17,000–19,000 檔/秒，仍低於 DESIGN 的 40,000 檔/秒目標；單一交易已把
  WAL commit 成本拿掉，剩餘瓶頸是逐列 INSERT 與每檔一次 `metadata()`。
  下一步：多列 `INSERT ... VALUES (...),(...)`、目錄跳過 `metadata()`、或兩階段寫入。
- 尚未提供增量掃描（目前每次都全掃）。
- Tauri 在 windows-gnu 下連結 `cdylib` 會踩到「export ordinal too large」，因此本專案
  只建置 binary crate（桌面版不需要 mobile 的 lib）。
