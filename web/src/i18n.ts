const en = {
  includeCaches: "Include node_modules / .git / target",
  keepStrategy: "Keep",
  keepOldest: "Oldest copy",
  keepNewest: "Newest copy",
  keepShortest: "Shortest path",
  cleanDuplicates: "Remove duplicates",
  cleanDuplicatesConfirm: "Remove {files} files ({size}) and keep {kept} copies? They go to the recycle bin.",
  cleanDuplicatesDone: "Moved {files} files ({size}) to the recycle bin.",
  frees: "frees {size}",
  revealShort: "Show",
  tabDuplicates: "Duplicates",
  scanDuplicates: "Find duplicates",
  duplicatesEmpty: "No duplicates found at this size.",
  duplicatesSummary: "{groups} groups · {files} files · {size} reclaimable",
  duplicatesTruncated: "Showing the first groups only.",
  minSize: "Minimum size",
  tagline: "disk usage",
  pathPlaceholder: "Folder to scan, e.g. C:\\Users",
  browse: "Browse",
  scan: "Scan",
  scanning: "Scanning",
  cancel: "Cancel",
  reveal: "Open in file manager",

  totalSize: "Total size",
  files: "Files",
  directories: "Directories",
  skipped: "Skipped",
  noScanYet: "no scan yet",
  runAScan: "run a scan",
  idle: "idle",
  allReadable: "all readable",
  permissionDenied: "permission denied",

  tabFiles: "Files",
  tabFolders: "Folders",
  tabChanges: "Changes",
  tabClean: "Clean",

  nameColumn: "Name",
  sizeColumn: "Size",

  emptyRoot: "Scan a folder to see its contents.",
  emptyFiles: "No files yet.",
  emptyFolders: "No folders yet.",
  emptyClean: "Nothing to clean in this scan.",
  emptyChanges: "Run a second scan to see what changed.",

  permanentDelete: "Permanently delete (skips the trash)",
  rulesLabel: "Rules",
  export: "Export",
  exportDone: "exported {count} rows",
  rulesLoading: "loading…",
  trash: "Trash",
  delete: "Delete",

  riskLow: "low",
  riskMedium: "medium",
  riskHigh: "high",

  added: "Added",
  removed: "Removed",
  grew: "Grew",

  settings: "Settings",
  theme: "Theme",
  language: "Language",
  themeSystem: "System",
  themeLight: "Light",
  themeDark: "Dark",
  close: "Close",

  confirmTrash: "Move {files} files ({size}) to the trash?\n\n{path}",
  confirmPermanent: "PERMANENTLY delete {files} files ({size})?\nThis cannot be undone.\n\n{path}",
  messageMoved: "moved {files} files ({size}) to trash",
  messageDeleted: "deleted {files} files ({size}) permanently",
  messageSkipped: ", {files} skipped",
  messageScanDone: "scan #{id}: {files} files in {ms} ms",
  messageFindings: "findings: {error}",
};

const zhTW: typeof en = {
  includeCaches: "包含 node_modules / .git / target",
  keepStrategy: "保留",
  keepOldest: "最舊的一份",
  keepNewest: "最新的一份",
  keepShortest: "路徑最短的",
  cleanDuplicates: "清理重複",
  cleanDuplicatesConfirm: "移除 {files} 個檔案（{size}），保留 {kept} 份？會移到回收桶。",
  cleanDuplicatesDone: "已把 {files} 個檔案（{size}）移到回收桶。",
  frees: "可省 {size}",
  revealShort: "顯示",
  tabDuplicates: "重複",
  scanDuplicates: "找出重複檔案",
  duplicatesEmpty: "這個大小以上沒有重複檔案。",
  duplicatesSummary: "{groups} 組 · {files} 個檔案 · 可釋放 {size}",
  duplicatesTruncated: "只顯示前幾組。",
  minSize: "最小大小",
  tagline: "磁碟用量",
  pathPlaceholder: "要掃描的資料夾，例如 C:\\Users",
  browse: "瀏覽",
  scan: "掃描",
  scanning: "掃描中",
  cancel: "取消",
  reveal: "在檔案總管中開啟",

  totalSize: "總大小",
  files: "檔案",
  directories: "資料夾",
  skipped: "略過",
  noScanYet: "尚未掃描",
  runAScan: "執行掃描",
  idle: "閒置",
  allReadable: "全部可讀",
  permissionDenied: "權限不足",

  tabFiles: "檔案",
  tabFolders: "資料夾",
  tabChanges: "變化",
  tabClean: "清理",

  nameColumn: "名稱",
  sizeColumn: "大小",

  emptyRoot: "掃描一個資料夾以查看內容。",
  emptyFiles: "尚無檔案。",
  emptyFolders: "尚無資料夾。",
  emptyClean: "這次掃描沒有可清理的項目。",
  emptyChanges: "再掃描一次就能看到變化。",

  permanentDelete: "永久刪除（不進回收桶）",
  rulesLabel: "規則",
  export: "匯出",
  exportDone: "已匯出 {count} 筆",
  rulesLoading: "載入中…",
  trash: "丟回收桶",
  delete: "刪除",

  riskLow: "低",
  riskMedium: "中",
  riskHigh: "高",

  added: "新增",
  removed: "移除",
  grew: "變大",

  settings: "設定",
  theme: "主題",
  language: "語言",
  themeSystem: "跟隨系統",
  themeLight: "淺色",
  themeDark: "深色",
  close: "關閉",

  confirmTrash: "要把 {files} 個檔案（{size}）移到回收桶嗎？\n\n{path}",
  confirmPermanent: "要永久刪除 {files} 個檔案（{size}）嗎？\n此操作無法復原。\n\n{path}",
  messageMoved: "已將 {files} 個檔案（{size}）移到回收桶",
  messageDeleted: "已永久刪除 {files} 個檔案（{size}）",
  messageSkipped: "，{files} 個略過",
  messageScanDone: "掃描 #{id}：{files} 個檔案，耗時 {ms} ms",
  messageFindings: "讀取規則失敗：{error}",
};

const zhCN: typeof en = {
  includeCaches: "包含 node_modules / .git / target",
  keepStrategy: "保留",
  keepOldest: "最旧的一份",
  keepNewest: "最新的一份",
  keepShortest: "路径最短的",
  cleanDuplicates: "清理重复",
  cleanDuplicatesConfirm: "移除 {files} 个文件（{size}），保留 {kept} 份？会移到回收站。",
  cleanDuplicatesDone: "已把 {files} 个文件（{size}）移到回收站。",
  frees: "可省 {size}",
  revealShort: "显示",
  tabDuplicates: "重复",
  scanDuplicates: "找出重复文件",
  duplicatesEmpty: "这个大小以上没有重复文件。",
  duplicatesSummary: "{groups} 组 · {files} 个文件 · 可释放 {size}",
  duplicatesTruncated: "只显示前几组。",
  minSize: "最小大小",
  tagline: "磁盘用量",
  pathPlaceholder: "要扫描的文件夹，例如 C:\\Users",
  browse: "浏览",
  scan: "扫描",
  scanning: "扫描中",
  cancel: "取消",
  reveal: "在资源管理器中打开",

  totalSize: "总大小",
  files: "文件",
  directories: "文件夹",
  skipped: "跳过",
  noScanYet: "尚未扫描",
  runAScan: "执行扫描",
  idle: "空闲",
  allReadable: "全部可读",
  permissionDenied: "权限不足",

  tabFiles: "文件",
  tabFolders: "文件夹",
  tabChanges: "变化",
  tabClean: "清理",

  nameColumn: "名称",
  sizeColumn: "大小",

  emptyRoot: "扫描一个文件夹以查看内容。",
  emptyFiles: "尚无文件。",
  emptyFolders: "尚无文件夹。",
  emptyClean: "这次扫描没有可清理的项目。",
  emptyChanges: "再扫描一次就能看到变化。",

  permanentDelete: "永久删除（不进回收站）",
  rulesLabel: "规则",
  export: "导出",
  exportDone: "已导出 {count} 条",
  rulesLoading: "加载中…",
  trash: "移到回收站",
  delete: "删除",

  riskLow: "低",
  riskMedium: "中",
  riskHigh: "高",

  added: "新增",
  removed: "移除",
  grew: "变大",

  settings: "设置",
  theme: "主题",
  language: "语言",
  themeSystem: "跟随系统",
  themeLight: "浅色",
  themeDark: "深色",
  close: "关闭",

  confirmTrash: "要把 {files} 个文件（{size}）移到回收站吗？\n\n{path}",
  confirmPermanent: "要永久删除 {files} 个文件（{size}）吗？\n此操作无法撤销。\n\n{path}",
  messageMoved: "已将 {files} 个文件（{size}）移到回收站",
  messageDeleted: "已永久删除 {files} 个文件（{size}）",
  messageSkipped: "，{files} 个已跳过",
  messageScanDone: "扫描 #{id}：{files} 个文件，耗时 {ms} ms",
  messageFindings: "读取规则失败：{error}",
};

export type Lang = "zh-TW" | "zh-CN" | "en";
export type TranslateKey = keyof typeof en;

export const LANGUAGES: Array<{ id: Lang; label: string }> = [
  { id: "zh-TW", label: "繁體中文" },
  { id: "zh-CN", label: "简体中文" },
  { id: "en", label: "English" },
];

const dictionaries: Record<Lang, typeof en> = {
  "zh-TW": zhTW,
  "zh-CN": zhCN,
  en,
};

export type Translate = (key: TranslateKey, vars?: Record<string, string | number>) => string;

export function translator(lang: Lang): Translate {
  const dictionary = dictionaries[lang] ?? en;
  return (key, vars) => {
    let text: string = dictionary[key] ?? en[key] ?? key;
    if (vars) {
      for (const [name, value] of Object.entries(vars)) {
        text = text.replaceAll(`{${name}}`, String(value));
      }
    }
    return text;
  };
}

export function detectLang(): Lang {
  const stored = localStorage.getItem("mydisk:lang");
  if (stored === "zh-TW" || stored === "zh-CN" || stored === "en") {
    return stored;
  }
  const browser = navigator.language.toLowerCase();
  if (browser.startsWith("zh")) {
    return /-(tw|hk|mo)/.test(browser) ? "zh-TW" : "zh-CN";
  }
  return "en";
}
