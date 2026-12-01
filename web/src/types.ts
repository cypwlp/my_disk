export type EntryKind = "file" | "dir" | "symlink" | "other";

export interface ScannedEntry {
  path: string;
  parent: string;
  name: string;
  kind: EntryKind;
  size: number;
  mtime: number | null;
}

export interface ScanSummary {
  id: number;
  root: string;
  status: string;
  files: number;
  dirs: number;
  bytes: number;
  skipped: number;
  startedAt: number;
  finishedAt: number | null;
}

export interface ScanProgress {
  seen: number;
  bytes: number;
}

export interface ScanDone {
  scanId: number;
  files: number;
  dirs: number;
  bytes: number;
  skipped: number;
  elapsedMs: number;
  cancelled: boolean;
}

export interface EntryChange {
  path: string;
  before: number;
  after: number;
  delta: number;
}

export interface DiffReport {
  fromScan: number;
  toScan: number;
  filesAdded: number;
  filesRemoved: number;
  filesGrew: number;
  filesShrank: number;
  addedBytes: number;
  removedBytes: number;
  grewBytes: number;
  shrankBytes: number;
  netDelta: number;
  topAdded: EntryChange[];
  topRemoved: EntryChange[];
  topGrew: EntryChange[];
  topShrank: EntryChange[];
}
