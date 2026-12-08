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

export type Risk = "low" | "medium" | "high";

export interface Finding {
  ruleId: string;
  ruleName: string;
  category: string;
  risk: Risk;
  root: string;
  bytes: number;
  files: number;
  minAgeDays: number;
  enabledByDefault: boolean;
}

export interface CleanReport {
  dryRun: boolean;
  deletedFiles: number;
  deletedBytes: number;
  skipped: Array<{ path: string; reason: string }>;
}

export interface Diagnostics {
  db: string | null;
  rulesPath: string | null;
  rulesFileExists: boolean;
  totalRules: number;
  customRules: number;
}

export interface DuplicateFile {
  path: string;
  modified: number | null;
}

export interface DuplicateGroup {
  size: number;
  hash: string;
  files: DuplicateFile[];
  wastedBytes: number;
}

export interface DuplicateReport {
  groups: DuplicateGroup[];
  candidateFiles: number;
  hashedFull: number;
  hashHits?: number;
  wastedBytes: number;
  truncated: boolean;
}
