# my_disk 設計文件

- 狀態：**設計階段，尚未動工**（第一行程式碼之前先凍結本文件 §6 驗收條件與 §7 不可破壞行為）
- 最後更新：2026-12-01
- 目標平台：Windows 10+ / Linux（glibc 2.31+）/ macOS 12+（Apple Silicon + Intel）

---

## 1. 目的與非目標

### 1.1 目的

1. **看得見**：讓使用者一眼看出「空間被什麼吃掉」，而不是只看到一個進度條。
2. **追得到**：保存每次掃描快照，能回答「這週哪裡長大了、長了多少」，而不是只有當下快照。
3. **收得回**：清理一律可回復（系統回收桶），且每一步都有稽核紀錄。
4. **三平台一致**：同一套語意、同一套鍵盤操作，只在必要處尊重平台慣例（Windows 登錄檔 / GNOME / networksetup 這類差異）。

### 1.2 非目標（v1 明確不做）

| 非目標 | 理由 |
|---|---|
| 自製分割表編輯器 | 寫壞 = 資料全毀，且各 OS/FS 語意不同；改為包裝原生命令（§8） |
| 解鎖或管理磁碟加密（BitLocker / LUKS / FileVault） | 屬 OS 職責，涉入即需處理金鑰託管，風險不成比例 |
| 雲端同步、遙測、上傳路徑 | 路徑本身就是敏感資訊（專案名、使用者名） |
| 檔案內容防毒／內容索引 | 超出範圍；去重只用雜湊 |
| 行動版 | 無意義 |

---

## 2. 技術棧決策紀錄（ADR-001，2026-12-01 查證）

| 層 | 選擇 | 版本（查證當日） | 理由 |
|---|---|---|---|
| 桌面殼 | **Tauri** | 2.13.0（3.0 為 alpha.6，**不採用**） | 安裝檔小、常駐記憶體低、可直接呼叫 OS API；與既有 `QuickArc` 專案同構，`crates/core` 經驗可複用 |
| 核心 | **Rust** | 1.98.1，`stable-x86_64-pc-windows-gnu` | 掃描為 IO/CPU 密集型；記憶體安全；可編譯成單一 CLI binary |
| 前端 | React + TypeScript + Vite | 19 / 5.x / 7.x | 與 `QuickArc/web` 一致 |
| UI 元件 | MUI 6 + Emotion | — | 同上，減少設計決策成本 |
| 大表格 | TanStack Table + TanStack Virtual | — | 10 萬列不虛擬化必卡 |
| Treemap | `d3-hierarchy` 算佈局 + Canvas 自繪 | — | SVG 在 10 萬節點會拖垮主執行緒 |
| 索引/歷史 | SQLite（`rusqlite` bundled 或純 Rust `redb`） | — | 需 SQL 查詢與差異比對；單檔、可備份 |
| 平行走訪 | `jwalk` 或 `ignore::WalkBuilder` | — | 可中斷、可平行 |
| 雜湊（去重） | `blake3` | — | 純 Rust、多執行緒、比 SHA-256 快一個量級 |
| 磁碟資訊 | `sysinfo` | — | 跨平台取掛載點與容量 |
| 平台 API | `windows`（Win32_*）/ `libc` / `objc2` | — | 已有先例 |
| 刪除 | `trash` | — | 走系統回收桶 |

### 2.1 建置前提（本機已驗證）

- `rustc`/`cargo` 在 `%USERPROFILE%\.cargo\bin`，**不在預設 PATH**，腳本需自行加入。
- 預設 toolchain 為 `windows-gnu`；MinGW-w64 位於 `D:\mingw64\mingw64\bin`（`gcc`/`ld`/`dlltool`/`windres` 齊備）。
- **MSVC 連結器不存在**（VS 2022 目錄下查無 `link.exe`/`cl.exe` 工具鏈）。因此：
  - 一律使用 `windows-gnu` 建置；
  - 避免引入需要 MSVC 或 `cc` 特規的 crate；若必須編 C，確認走 MinGW `gcc`。
- Node 26.13 / npm 11.20 已就緒；Docker 29.6.2 已就緒（供整合測試用的假目錄樹不需要，但供 CI 需要）。

### 2.2 為什麼不是 Avalonia / Electron

- **Avalonia**：可行且成熟，但與 `QuickArc` 的重複投資為零；且 .NET 桌面在本機需另備發佈流程。
- **Electron**：安裝檔 100MB+、常駐記憶體高，而它的優勢（Node 生態）在本專案用不到——真正幹活的是 native 呼叫。
- Tauri 的唯一結構性風險是 **3.x 已在 alpha**：本專案固定在 2.13，且把 Tauri 專屬程式碼壓在 `src-tauri/` 一層，升級時只需改該層。

---

## 3. 架構

```
my_disk/
  Cargo.toml                 # workspace: crates/core, crates/cli, src-tauri
  crates/
    core/                    # 純 Rust、無 UI、無 Tauri 依賴，可獨立 cargo test
      src/scan.rs            # 平行走訪 + 事件流 + 取消
      src/fastpath/win.rs    # MFT/USN 快路徑（可選，需管理員）
      src/fastpath/unix.rs   # macOS getattrlistbulk / Linux getdents+statx
      src/index.rs           # SQLite schema、寫入批次、查詢（top-N、treemap aggregate）
      src/diff.rs            # 快照差異（新增/長大/縮小/消失）
      src/classify.rs        # 分類（快取/暫存/安裝殘留/媒體/開發產物）
      src/rules.rs           # 清理規則引擎（宣告式，內建 + 使用者自訂）
      src/dupe.rs            # 去重：size → 首尾 64KB blake3 → 全檔 blake3
      src/guard.rs           # 路徑守門（黑名單、symlink 逃逸、canonicalize 比對）
      src/trash.rs           # 刪除（預設回收桶）
      src/audit.rs           # append-only 稽核日誌
      src/volume.rs          # 掛載點、容量、檔案系統、可選 SMART
      src/jobs.rs            # 工作佇列（沿用 QuickArc 模式）
      src/models.rs          # 對外 DTO（serde）
  crates/cli/                # mydisk scan / report / clean --dry-run（無 GUI，供排程與 CI）
  src-tauri/                 # 薄殼：command → core、事件推進度、特權助手啟動
  web/                       # React + TS + Vite
  tests/                     # 跨 crate 整合測試 + 效能基準
```

**分層鐵律**：`crates/core` 不得 `use tauri`。所有與 OS 互動的程式碼集中在 `core`，前端只送「意圖」（清理哪些 finding），不送「命令」。

---

## 4. 資料模型（SQLite）

```sql
-- 磁碟（以 mount point + fs uuid 識別，避免磁碟代號變動）
CREATE TABLE volume (
  id INTEGER PRIMARY KEY,
  fs_uuid TEXT, mount_point TEXT NOT NULL, fs_type TEXT,
  label TEXT, total_bytes INTEGER, serial TEXT,
  UNIQUE(fs_uuid, mount_point)
);

-- 一次掃描
CREATE TABLE scan (
  id INTEGER PRIMARY KEY,
  volume_id INTEGER NOT NULL REFERENCES volume(id),
  root TEXT NOT NULL,
  started_at INTEGER NOT NULL, finished_at INTEGER,
  status TEXT NOT NULL,            -- running | done | cancelled | failed
  entries_seen INTEGER DEFAULT 0,
  app_version TEXT, options_json TEXT
);

-- 檔案與目錄（一次掃描一份，量大，只存必要欄位）
CREATE TABLE entry (
  scan_id INTEGER NOT NULL REFERENCES scan(id) ON DELETE CASCADE,
  parent_id INTEGER,               -- NULL = 根
  name TEXT NOT NULL,
  is_dir INTEGER NOT NULL,
  size INTEGER NOT NULL,           -- 目錄為「直接子項總和」，由聚合階段填入
  mtime INTEGER,
  file_index INTEGER,              -- Windows FileIndex / Unix inode，供增量比對
  ext TEXT,                        -- 小寫副檔名，供分類與 treemap
  flags INTEGER DEFAULT 0          -- 隱藏/系統/唯讀/symlink
);
CREATE INDEX idx_entry_parent ON entry(scan_id, parent_id);
CREATE INDEX idx_entry_size   ON entry(scan_id, size DESC);

-- 清理規則（內建隨版本更新，使用者可覆寫）
CREATE TABLE rule (
  id TEXT PRIMARY KEY, name TEXT NOT NULL, category TEXT NOT NULL,
  platforms TEXT NOT NULL,          -- win|linux|mac
  paths TEXT NOT NULL,              -- glob 或 %LOCALAPPDATA% 等變數展開
  min_age_days INTEGER DEFAULT 0,
  risk TEXT NOT NULL,               -- low | medium | high
  source TEXT NOT NULL              -- builtin | user
);

-- 一次掃描中命中的清理項目（先產生，再由使用者確認）
CREATE TABLE finding (
  id INTEGER PRIMARY KEY,
  scan_id INTEGER NOT NULL REFERENCES scan(id) ON DELETE CASCADE,
  rule_id TEXT NOT NULL, path TEXT NOT NULL, bytes INTEGER NOT NULL,
  risk TEXT NOT NULL, selected_by_default INTEGER NOT NULL DEFAULT 0
);

-- 稽核（append-only；刪除/搬移一律留痕）
CREATE TABLE audit (
  id INTEGER PRIMARY KEY,
  ts INTEGER NOT NULL, action TEXT NOT NULL,
  target TEXT NOT NULL, bytes INTEGER,
  dry_run INTEGER NOT NULL, result TEXT NOT NULL, detail TEXT
);
```

**保留策略**：預設保留最近 30 天、最多 30 份 `scan`；超出時刪最舊（`ON DELETE CASCADE` 清 `entry`）。使用者可在設定改。

**增量掃描**：以 `(volume.serial, entry.file_index, entry.mtime, entry.size)` 比對上一份快照；父目錄 `mtime` 未變且子項集合未變 ⇒ 整棵子樹剪枝（前提是 FS 有可信 mtime，Windows 的 USN Journal 可提供更強保證）。

---

## 5. 關鍵流程

### 5.1 掃描（可取消、可續跑）

1. 前端呼叫 `scan_start { volume_id, root, options }` → 回傳 `scan_id`（立即返回，不阻塞）。
2. `core::scan` 以 `jwalk` 平行走訪，每 N=2048 筆或每 200ms 以**合併節流**（最多 10Hz）發 `scan://progress { scan_id, seen, bytes, current_path }`。
3. 取消：`scan_cancel { scan_id }` 設定 token；走訪迴圈每批檢查一次，已寫入的資料保留並標記 `cancelled`（**部分結果仍可看**）。
4. 權限錯誤（`EACCES`/`ERROR_ACCESS_DENIED`）計入 `skipped[]`，**不得中斷整趟掃描**。
5. 完成後進入聚合階段：由葉往根累加目錄大小（單一 SQL 遞迴或 Rust 端由後序遍歷），然後 `status='done'`。
6. 寫快照 → 觸發差異計算（`diff.rs`）→ 發 `scan://done`。

### 5.2 快照差異（差異報告）

比較「本次 vs 上次可比較的掃描」（同 volume、同 root、狀態為 done）：
- 新增目錄／檔案（上次不存在）
- 長大最多 Top 50（含百分比）
- 消失（被刪或搬走）
- 淨變化量與分類佔比

**這是本產品的主要差異化功能**，UI 必須能一鍵回答「這週誰吃了 8GB」。

### 5.3 清理（預設 dry-run）

1. 依 `rule` 產生 `finding`（唯讀掃描，不刪任何東西）。
2. UI 顯示「將刪除什麼 / 釋放多少 / 風險等級」，`risk=high` 預設**不勾選**。
3. 使用者確認 → `clean_apply { finding_ids, mode: trash|permanent }`。
4. `mode=trash`（預設）：逐項送系統回收桶；失敗項不中斷，回報清單。
5. 每項寫 `audit`；完成後重新掃描受影響子樹以更新畫面。

### 5.4 去重

1. 依 `size` 分組，只處理 `size >= 閾值`（預設 1MB）且 `count >= 2`。
2. 讀首尾各 64KB 算 `blake3` → 分組。
3. 同組再算全檔 `blake3`（串流、可取消）→ 得到真正重複組。
4. **保留策略**：預設保留最舊（`mtime` 最小）或路徑最短者，其餘標記；刪除一律走 §5.3 流程。

---

## 6. 驗收條件（Definition of Done）

每一條都要有對應的自動測試或明確的手動步驟，否則不算完成。

### P1 — 唯讀統計與分析（先做，零風險）

- [ ] **AC-P1-1** 能列出所有掛載卷（Windows 磁碟機、Linux 掛載點、macOS 卷），顯示 total/free/fs_type，且與 OS 工具（`df -h` / `Get-PSDrive`）誤差 < 1%。
- [ ] **AC-P1-2** 對 10 萬檔案 / 50GB 的目錄樹，掃描可完成且目錄大小總和與 `du -sb` 誤差 < 0.5%。
- [ ] **AC-P1-3** 掃描中按取消，3 秒內停止，已掃結果可瀏覽並標記為「部分結果」。
- [ ] **AC-P1-4** 遇到無權限目錄不中斷，且在 UI 明確列出「N 個目錄無法讀取」。
- [ ] **AC-P1-5** Treemap 可下鑽至單一檔案；10 萬節點下拖曳與縮放維持 > 30fps（量測方式見 §9）。
- [ ] **AC-P1-6** 兩次掃描之間有 1GB 新增時，差異報告能指出**具體是哪個子目錄**貢獻最多，誤差 < 1%。
- [ ] **AC-P1-7** 資料庫在掃描 100 萬檔案後 < 2GB，且「Top 100 大檔案」查詢 < 100ms。
- [ ] **AC-P1-8** 全程唯讀：P1 版本不存在任何刪除 API（以 `grep -r "remove_file\|remove_dir\|trash::" crates/core` 為空驗證）。

### P2 — 清理（可回復）

- [ ] **AC-P2-1** `dry-run` 報告與實際執行的項目集合完全一致（以測試比對 `finding_ids` 與稽核紀錄）。
- [ ] **AC-P2-2** 預設模式下所有刪除都可在系統回收桶復原（三平台各驗一次）。
- [ ] **AC-P2-3** 命中黑名單路徑（`C:\Windows\System32`、`/etc`、`/usr`、`/System`、`~/Library/Keychains` 等）的規則在 UI 層**無法被勾選**，且 core 層二次拒絕。
- [ ] **AC-P2-4** 單一項目刪除失敗（鎖檔／權限）不影響其餘項目，且失敗清單可見。
- [ ] **AC-P2-5** 每次執行都產生完整稽核紀錄（時間、項目、bytes、dry_run、結果）。
- [ ] **AC-P2-6** 使用者自訂規則檔案格式錯誤時，載入失敗但**不影響既有規則**，並顯示錯誤行號。

### P3 — 調整／分區（紅線，最後評估）

- [ ] **AC-P3-1** 任何破壞性磁碟操作前，UI 必須顯示**將執行的完整等價命令**（例如 `diskutil resizeVolume ...`）。
- [ ] **AC-P3-2** 需要管理員/root 的操作，提權助手必須是獨立執行檔，且以 token 驗證呼叫方（不得讓前端直接取得特權）。
- [ ] **AC-P3-3** 操作前檢查加密狀態（BitLocker/LUKS/FileVault）與可用空間，條件不符即拒絕。
- [ ] **AC-P3-4** 操作後自動重掃並比對預期結果；不符即回報，**不嘗試自動回復**（自動回復更危險）。
- [ ] **AC-P3-5** 預設關閉：功能需在設定中明確開啟，並顯示風險說明。

---

## 7. 不可破壞的行為（Invariants）

1. **唯讀優先**：除 `clean_apply` 與 P3 操作外，不得有任何寫入檔案系統的路徑。
2. **不跟隨 symlink／junction**：走訪時 `lstat` 語意，遇到連結只記錄不進入；避免無限迴圈與跨卷逃逸。
3. **路徑守門雙層**：`core::guard` 在產生 finding 時檢查一次，在執行刪除前**再檢查一次**（TOCTOU 防護：執行前重新 `canonicalize` 並比對父目錄）。
4. **黑名單不可覆寫**：使用者可以在 `rule` 加規則，但不能把黑名單路徑變成可刪。
5. **取消即停**：任何長時間任務都必須支援取消，且取消不得留下半寫入的資料庫狀態（以交易包住批次寫入）。
6. **稽核 append-only**：不提供刪除稽核紀錄的 API。
7. **不信任前端**：所有路徑與大小由 core 重新計算，前端送來的 `bytes` 只用於顯示。
8. **不寫入使用者資料目錄之外**：設定與資料庫在 `%APPDATA%\my_disk`、`~/.local/share/my_disk`、`~/Library/Application Support/my_disk`。
9. **失敗不靜默**：任何被跳過的項目都要能在 UI 查到原因。
10. **同一時間只允許一個掃描執行**；第二次請求回傳明確錯誤而非排隊。

---

## 8. 跨平台與權限

| | 一般權限可做 | 需提權 | 提權機制 |
|---|---|---|---|
| Windows | 使用者目錄掃描/清理 | `C:\Windows`、其他使用者、MFT 快路徑、分區 | sidecar + UAC manifest |
| Linux | `$HOME` 掃描/清理 | `/var`、`/usr`、其他使用者 | `pkexec` / polkit |
| macOS | 使用者目錄 | 全卷掃描（需 **Full Disk Access**）、分區 | TCC 授權 + launchd helper |

- macOS 需在首次啟動引導使用者到「系統設定 → 隱私權與安全性 → 完整磁碟存取權」。
- Linux 對 Flatpak/Snap 沙箱不友善 → 發佈以 AppImage + deb 為主。
- P3 的實作方式：**包裝原生命令**（Windows `Get-Partition`/`Resize-Partition`，Linux `parted`/`resize2fs`/`lvm`，macOS `diskutil`），永不自行寫入分割表。

---

## 9. 效能目標與量測方法

| 指標 | 目標 | 量測方式 |
|---|---|---|
| 掃描吞吐（熱快取） | ≥ 40,000 entries/s | `tests/bench_scan.rs`（`cargo bench` 或 `--release` 計時） |
| 掃描吞吐（冷快取，NVMe） | ≥ 15,000 entries/s | 手動：`sudo sh -c 'echo 3 > /proc/sys/vm/drop_caches'` / Windows 重啟後首次 |
| 100 萬檔案記憶體峰值 | < 400 MB | 以 `sysinfo` 取樣，測試中斷言 |
| 首屏可互動 | < 300 ms | Playwright + Performance API |
| Treemap 互動 | > 30fps @ 10 萬節點 | 前端 `requestAnimationFrame` 取樣 |
| 資料庫寫入 | 分批 1,000 筆/交易 | 壓測 100 萬筆 < 60s |

---

## 10. 測試清單

| 層級 | 內容 | 工具 | 何時跑 |
|---|---|---|---|
| 單元 | 走訪（含 3 層 temp tree）、取消、EACCES 容錯、聚合正確性 | `cargo test -p mydisk-core` | 每次 commit |
| 單元 | 守門（`../`、絕對路徑、symlink 逃逸、大小寫/長路徑） | 同上 | 每次 commit |
| 單元 | 規則比對（glob、平台過濾、min_age）、差異計算 | 同上 | 每次 commit |
| 單元 | 去重 pipeline（同 size 不同內容不得誤判） | 同上 | 每次 commit |
| 整合 | temp 樹 → 掃描 → SQLite → Top-N / treemap 查詢 | `cargo test -p mydisk-core --test integration` | 每次 commit |
| 契約 | Tauri command 的請求/回應 JSON schema 凍結（前端型別由此產生） | `serde` 快照測試 | 每次 commit |
| CLI | `mydisk scan/report/clean --dry-run` 端到端 | `assert_cmd` | 每次 commit |
| E2E | 開 App → 掃描 → 下鑽 → 產生差異報告 | Playwright + `tauri-driver` | 每次 release 前 |
| 手動矩陣 | Win(NTFS/ReFS) × Linux(ext4/btrfs/xfs) × macOS(APFS) | checklist | 每次 release 前 |
| 效能 | 上表 §9 | 基準腳本 | 每次 release 前 |
| 安全 | `cargo audit`、`cargo deny`（授權與重複依賴） | CI | 每週 + 每次 release |

**測試資料原則**：整合測試只用自建 temp tree（不依賴真實磁碟），且每個測試結束自行清理；CI 上不得觸碰使用者的真實路徑。

---

## 11. 風險與待決事項

| 風險 | 影響 | 對策 |
|---|---|---|
| Windows 非管理員權限掃描很慢（無 MFT 快路徑） | 使用者體感差 | P1 先做一般權限版本；MFT 快路徑列為可選加速，需提權時明確提示 |
| macOS Full Disk Access 被拒絕 | 掃描結果不完整 | 明確顯示「已跳過 N 個受保護目錄」，並提供授權引導 |
| APFS 快照／Time Machine 本地快照佔用空間但非一般檔案 | 使用者覺得「數字對不上」 | `volume.rs` 額外列出本地快照佔用量（`tmutil listlocalsnapshots`） |
| SQLite 在 100 萬+ 檔案時寫入慢 | 掃描尾段延遲 | 批次交易 + WAL；必要時分片表 |
| Tauri 3 破壞性變更 | 升級成本 | 版本鎖 2.13，Tauri 相關程式碼限縮在 `src-tauri/` |
| 使用者誤刪重要檔案 | 信任崩塌 | 預設回收桶、high risk 預設不勾、黑名單、稽核、dry-run |

待決：
1. SQLite 用 `rusqlite`（需 gcc 編 C）還是純 Rust `redb`？→ 傾向 `rusqlite`（SQL 查詢能力不可取代），建置時確認走 MinGW。
2. 首版是否支援網路磁碟／外接卷？→ 建議：可掃描、但**不提供清理**（SMB 的 mtime/size 不可信）。
3. 差異報告的排程掃描（每日自動快照）是否 v1 就要？→ 建議 v1.1。
