# my_disk

跨平台磁碟管理工具（Windows / Linux / macOS）。設計、驗收條件與不可破壞行為見 [`DESIGN.md`](DESIGN.md)。

**目前進度：P1（唯讀統計與分析）核心**

```
crates/core/     掃描器（平行、可取消）、SQLite 索引、快照差異、路徑守門
crates/cli/      無 GUI 的 scan / top / dirs / diff / summary
src-tauri/       (下一批) 桌面殼：command → core、進度事件
web/             (下一批) React + Treemap
```

## 用法

```powershell
cargo build --release

mydisk-cli.exe scan  D:\Projects --db index.db
mydisk-cli.exe top   --db index.db --limit 20      # 最大的檔案
mydisk-cli.exe dirs  --db index.db --limit 20      # 最大的目錄
mydisk-cli.exe summary --db index.db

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

## 驗證

```powershell
cargo test --workspace      # 9 個測試
```

實測（release，Windows / NTFS）：

| 樣本 | 結果 |
| --- | --- |
| `signal-rmvc-chat`（593 檔） | 45 ms，與 `du -sb` 誤差 **0 bytes** |
| `my_ccsw`（12,945 檔 / 4.0 GB） | 2.05 s（含 SQLite 寫入） |

## 已知落差

- 掃描吞吐約 6,300 檔/秒，低於 DESIGN 的 40,000 檔/秒目標；瓶頸在 SQLite 逐列寫入。下一步：加大交易批次、或先寫緊湊二進位再匯入。
- 尚未提供增量掃描（目前每次都全掃）。
