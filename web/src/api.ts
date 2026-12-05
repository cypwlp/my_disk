import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  DuplicateReport,
  CleanReport,
  DiffReport,
  Diagnostics,
  Finding,
  ScanDone,
  ScanProgress,
  ScanSummary,
  ScannedEntry,
} from "./types";

export const api = {
  defaultDb: () => invoke<string>("default_db"),
  openDb: (db: string) => invoke<void>("open_db", { db }),
  scanStart: (root: string, db: string) => invoke<number>("scan_start", { root, db }),
  scanCancel: () => invoke<boolean>("scan_cancel"),
  scans: (limit = 20) => invoke<ScanSummary[]>("scans", { limit }),
  summary: (scanId: number) => invoke<ScanSummary | null>("summary", { scanId }),
  topFiles: (scanId: number, limit = 100) => invoke<ScannedEntry[]>("top_files", { scanId, limit }),
  largestDirs: (scanId: number, limit = 100) =>
    invoke<ScannedEntry[]>("largest_dirs", { scanId, limit }),
  children: (scanId: number, parent: string) =>
    invoke<ScannedEntry[]>("children", { scanId, parent }),
  diff: (from: number, to: number, limit = 30) =>
    invoke<DiffReport>("diff", { from, to, limit }),
  duplicates: (scanId: number, minSize: number, includeCaches: boolean, limit = 200) =>
    invoke<DuplicateReport>("duplicates", { scanId, minSize, includeCaches, limit }),
  dupesClean: (scanId: number, minSize: number, keep: string, dryRun: boolean) =>
    invoke<CleanReport>("dupes_clean", { scanId, minSize, keep, dryRun }),
  findings: (scanId: number) => invoke<Finding[]>("findings", { scanId }),
  exportCsv: (scanId: number, path: string) =>
    invoke<number>("export_csv", { scanId, path }),
  diagnostics: () => invoke<Diagnostics>("diagnostics"),
  cleanApply: (args: {
    scanId: number;
    ruleId: string;
    root: string;
    minAgeDays: number;
    limit: number;
    mode: "trash" | "permanent";
    confirm: boolean;
  }) => invoke<CleanReport>("clean_apply", args),
};

export const events = {
  progress: (handler: (progress: ScanProgress) => void) =>
    listen<ScanProgress>("scan://progress", (event) => handler(event.payload)),
  done: (handler: (done: ScanDone) => void) =>
    listen<ScanDone>("scan://done", (event) => handler(event.payload)),
};
