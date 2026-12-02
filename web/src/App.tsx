import { useEffect, useMemo, useState } from "react";
import { api, events } from "./api";
import { FileTable } from "./FileTable";
import { Treemap, formatBytes } from "./Treemap";
import { IconDisk, IconEmpty, IconFolder, IconScan, IconStop, IconTrash } from "./Icons";
import type {
  Diagnostics,
  DiffReport,
  Finding,
  ScanProgress,
  ScanSummary,
  ScannedEntry,
} from "./types";

type Panel = "largest" | "dirs" | "changes" | "clean";

export default function App() {
  const [db, setDb] = useState("");
  const [root, setRoot] = useState("");
  const [scans, setScans] = useState<ScanSummary[]>([]);
  const [scanId, setScanId] = useState<number | null>(null);
  const [summary, setSummary] = useState<ScanSummary | null>(null);
  const [path, setPath] = useState("");
  const [entries, setEntries] = useState<ScannedEntry[]>([]);
  const [panel, setPanel] = useState<Panel>("largest");
  const [panelEntries, setPanelEntries] = useState<ScannedEntry[]>([]);
  const [diff, setDiff] = useState<DiffReport | null>(null);
  const [findings, setFindings] = useState<Finding[]>([]);
  const [permanent, setPermanent] = useState(false);
  const [diagnostics, setDiagnostics] = useState<Diagnostics | null>(null);
  const [progress, setProgress] = useState<ScanProgress | null>(null);
  const [scanning, setScanning] = useState(false);
  const [message, setMessage] = useState("");

  useEffect(() => {
    void (async () => {
      try {
        const defaultPath = await api.defaultDb();
        setDb(defaultPath);
        await api.openDb(defaultPath);
        setDiagnostics(await api.diagnostics());
        const list = await api.scans(20);
        setScans(list);
        if (list.length > 0) {
          setScanId(list[0].id);
          setPath(list[0].root);
          setRoot(list[0].root);
        }
      } catch (error) {
        setMessage(String(error));
      }
    })();
  }, []);

  useEffect(() => {
    const disposers: Array<() => void> = [];
    void events.progress(setProgress).then((dispose) => disposers.push(dispose));
    void events
      .done((done) => {
        setMessage(
          `scan #${done.scanId}: ${done.files.toLocaleString()} files in ${done.elapsedMs} ms`,
        );
      })
      .then((dispose) => disposers.push(dispose));
    return () => disposers.forEach((dispose) => dispose());
  }, []);

  useEffect(() => {
    if (scanId === null || !path) return;
    void api
      .children(scanId, path)
      .then(setEntries)
      .catch((error) => setMessage(String(error)));
  }, [scanId, path]);

  useEffect(() => {
    if (scanId === null) return;
    void api.summary(scanId).then(setSummary);

    if (panel === "largest") {
      void api.topFiles(scanId).then(setPanelEntries);
    } else if (panel === "dirs") {
      void api.largestDirs(scanId).then(setPanelEntries);
    } else if (panel === "clean") {
      void api
        .findings(scanId)
        .then(setFindings)
        .catch((error) => {
          setFindings([]);
          setMessage(`findings: ${String(error)}`);
        });
    } else {
      const previous = scans.find((scan) => scan.id < scanId);
      if (!previous) {
        setDiff(null);
        return;
      }
      void api.diff(previous.id, scanId).then(setDiff).catch(() => setDiff(null));
    }
  }, [scanId, panel, scans]);

  const crumbs = useMemo(() => {
    const separator = path.includes("\\") ? "\\" : "/";
    const parts = path.split(/[\\/]+/).filter(Boolean);
    const items: Array<{ label: string; value: string }> = [];
    let accumulated = "";
    for (const part of parts) {
      if (!accumulated) {
        accumulated = separator === "\\" ? part : `/${part}`;
      } else {
        accumulated = accumulated.endsWith(separator)
          ? accumulated + part
          : accumulated + separator + part;
      }
      items.push({ label: part, value: accumulated });
    }
    return items;
  }, [path]);

  const startScan = async () => {
    if (!root.trim() || scanning) return;
    setScanning(true);
    setProgress(null);
    setMessage("");
    try {
      const id = await api.scanStart(root, db);
      const list = await api.scans(20);
      setScans(list);
      setScanId(id);
      setPath(root);
    } catch (error) {
      setMessage(String(error));
    } finally {
      setScanning(false);
    }
  };

  const clean = async (finding: Finding) => {
    if (scanId === null) return;
    const confirmed = window.confirm(
      permanent
        ? `PERMANENTLY delete ${finding.files} files (${formatBytes(finding.bytes)})?\nThis cannot be undone.\n\n${finding.root}`
        : `Move ${finding.files} files (${formatBytes(finding.bytes)}) to the trash?\n\n${finding.root}`,
    );
    if (!confirmed) return;

    try {
      const report = await api.cleanApply({
        scanId,
        ruleId: finding.ruleId,
        root: finding.root,
        minAgeDays: finding.minAgeDays,
        limit: 500,
        mode: permanent ? "permanent" : "trash",
        confirm: true,
      });
      const skipped = report.skipped.length > 0 ? `, ${report.skipped.length} skipped` : "";
      setMessage(
        `${permanent ? "deleted" : "moved"} ${report.deletedFiles} files (${formatBytes(
          report.deletedBytes,
        )})${permanent ? " permanently" : " to trash"}${skipped}`,
      );
      setFindings(await api.findings(scanId));
      if (path) setEntries(await api.children(scanId, path));
    } catch (error) {
      setMessage(String(error));
    }
  };

  const scanned = summary ? new Date(summary.startedAt * 1000).toLocaleString() : null;

  return (
    <div className="app">
      <header>
        <div className="brand">
          <div className="brand-mark">
            <IconDisk width={18} height={18} />
          </div>
          <div className="brand-text">
            <strong>my_disk</strong>
            <small>disk usage</small>
          </div>
        </div>

        <div className="path-field">
          <IconFolder width={14} height={14} />
          <input
            value={root}
            placeholder="Folder to scan, e.g. C:\Users"
            onChange={(event) => setRoot(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter") void startScan();
            }}
          />
        </div>

        <button className="primary" onClick={() => void startScan()} disabled={scanning}>
          {scanning ? <IconStop width={14} height={14} /> : <IconScan width={14} height={14} />}
          {scanning ? "Scanning" : "Scan"}
        </button>
        <button className="ghost" onClick={() => void api.scanCancel()} disabled={!scanning}>
          Cancel
        </button>

        <select
          value={scanId ?? ""}
          onChange={(event) => {
            const id = Number(event.target.value);
            const scan = scans.find((candidate) => candidate.id === id);
            if (scan) {
              setScanId(id);
              setPath(scan.root);
              setRoot(scan.root);
            }
          }}
        >
          {scans.map((scan) => (
            <option key={scan.id} value={scan.id}>
              #{scan.id} · {new Date(scan.startedAt * 1000).toLocaleString()} · {scan.status}
            </option>
          ))}
        </select>
      </header>

      <div className="status">
        <span className="path">{db}</span>
        {scanning ? (
          <>
            <div className="progress">
              <span />
            </div>
            <span>{progress ? `${progress.seen.toLocaleString()} entries` : "starting…"}</span>
          </>
        ) : null}
        {message ? <span className="message">{message}</span> : null}
      </div>

      <div className="stats">
        <div className="stat">
          <div className="label">Total size</div>
          <div className="value">{summary ? formatBytes(summary.bytes) : "—"}</div>
          <div className="sub">{scanned ?? "no scan yet"}</div>
        </div>
        <div className="stat">
          <div className="label">Files</div>
          <div className="value">{summary ? summary.files.toLocaleString() : "—"}</div>
          <div className="sub">{summary ? `scan #${summary.id}` : "run a scan"}</div>
        </div>
        <div className="stat">
          <div className="label">Directories</div>
          <div className="value">{summary ? summary.dirs.toLocaleString() : "—"}</div>
          <div className="sub">{summary?.status ?? "idle"}</div>
        </div>
        <div className="stat">
          <div className="label">Skipped</div>
          <div className="value">{summary ? summary.skipped.toLocaleString() : "—"}</div>
          <div className="sub">{summary?.skipped ? "permission denied" : "all readable"}</div>
        </div>
      </div>

      <main>
        <section className="card browser">
          <div className="card-header">
            <div className="crumbs">
              {crumbs.map((crumb, index) => (
                <span key={crumb.value} style={{ display: "inline-flex", alignItems: "center", gap: 4 }}>
                  {index > 0 ? <span className="sep">/</span> : null}
                  <button onClick={() => setPath(crumb.value)}>{crumb.label}</button>
                </span>
              ))}
              {crumbs.length === 0 ? <span className="hint">No folder selected</span> : null}
            </div>
          </div>

          <Treemap items={entries} onOpen={setPath} />
          <div className="table-wrap">
            <FileTable items={entries} onOpen={setPath} empty="Scan a folder to see its contents." />
          </div>
        </section>

        <aside className="card">
          <div className="tabs">
            <button className={panel === "largest" ? "active" : ""} onClick={() => setPanel("largest")}>
              Files
            </button>
            <button className={panel === "dirs" ? "active" : ""} onClick={() => setPanel("dirs")}>
              Folders
            </button>
            <button className={panel === "changes" ? "active" : ""} onClick={() => setPanel("changes")}>
              Changes
            </button>
            <button className={panel === "clean" ? "active" : ""} onClick={() => setPanel("clean")}>
              Clean
            </button>
          </div>

          <div className="side-body">
            {panel === "clean" ? (
              <div className="clean">
                <div className="clean-options">
                  <label className="permanent-toggle">
                    <input
                      type="checkbox"
                      checked={permanent}
                      onChange={(event) => setPermanent(event.target.checked)}
                    />
                    Permanently delete (skips the trash)
                  </label>
                  <div className="hint" title={diagnostics?.rulesPath ?? undefined}>
                    Rules: {diagnostics?.rulesPath ?? "loading…"}
                    {diagnostics
                      ? ` · ${diagnostics.customRules} custom / ${diagnostics.totalRules} total`
                      : ""}
                  </div>
                </div>

                {findings.length === 0 ? (
                  <div className="empty">
                    <IconEmpty />
                    <span>Nothing to clean in this scan.</span>
                  </div>
                ) : (
                  <ul className="findings">
                    {findings.map((finding) => (
                      <li key={`${finding.ruleId}-${finding.root}`}>
                        <div className="finding-head">
                          <span className={`risk ${finding.risk}`}>{finding.risk}</span>
                          <strong>{formatBytes(finding.bytes)}</strong>
                          <span className="muted">{finding.files} files</span>
                        </div>
                        <div className="finding-path" title={finding.root}>
                          {finding.root}
                        </div>
                        <div className="finding-foot">
                          <span className="rule">{finding.ruleName}</span>
                          <button onClick={() => void clean(finding)}>
                            <IconTrash width={13} height={13} />
                            {permanent ? "Delete" : "Trash"}
                          </button>
                        </div>
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            ) : panel === "changes" ? (
              diff ? (
                <div className="diff">
                  <div className="diff-head">
                    <strong>
                      #{diff.fromScan} → #{diff.toScan}
                    </strong>
                    <span className={`net ${diff.netDelta >= 0 ? "up" : "down"}`}>
                      {diff.netDelta >= 0 ? "+" : "-"}
                      {formatBytes(Math.abs(diff.netDelta))}
                    </span>
                  </div>
                  <div className="diff-stats">
                    <div>
                      <div className="k">Added</div>
                      <div className="v">{formatBytes(diff.addedBytes)}</div>
                    </div>
                    <div>
                      <div className="k">Removed</div>
                      <div className="v">{formatBytes(diff.removedBytes)}</div>
                    </div>
                    <div>
                      <div className="k">Grew</div>
                      <div className="v">{formatBytes(diff.grewBytes)}</div>
                    </div>
                  </div>
                  <ul className="changes">
                    {diff.topGrew.map((change) => (
                      <li key={change.path}>
                        <span className="delta">+{formatBytes(change.delta)}</span>
                        <span className="path" title={change.path}>
                          {change.path}
                        </span>
                      </li>
                    ))}
                  </ul>
                </div>
              ) : (
                <div className="empty">
                  <IconEmpty />
                  <span>Run a second scan to see what changed.</span>
                </div>
              )
            ) : (
              <FileTable
                items={panelEntries}
                onOpen={setPath}
                empty={panel === "dirs" ? "No folders yet." : "No files yet."}
              />
            )}
          </div>
        </aside>
      </main>
    </div>
  );
}
