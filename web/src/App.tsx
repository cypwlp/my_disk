import { useEffect, useMemo, useState } from "react";
import { api, events } from "./api";
import { FileTable } from "./FileTable";
import { Treemap, formatBytes } from "./Treemap";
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

  const clean = async (finding: Finding) => {
    if (scanId === null) return;
    const confirmed = window.confirm(
      permanent
        ? `PERMANENTLY delete ${finding.files} files (${formatBytes(finding.bytes)})?
This cannot be undone.

${finding.root}`
        : `Move ${finding.files} files (${formatBytes(finding.bytes)}) to the trash?

${finding.root}`,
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

  return (
    <div className="app">
      <header>
        <div className="brand">my_disk</div>
        <input
          value={root}
          placeholder="Folder to scan, e.g. C:\Users"
          onChange={(event) => setRoot(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter") void startScan();
          }}
        />
        <button onClick={() => void startScan()} disabled={scanning}>
          {scanning ? "Scanning…" : "Scan"}
        </button>
        <button
          className="ghost"
          onClick={() => void api.scanCancel()}
          disabled={!scanning}
        >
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
        {scanning && progress ? (
          <span>
            {progress.seen.toLocaleString()} entries · {formatBytes(progress.bytes)}
          </span>
        ) : null}
        {summary ? (
          <span>
            #{summary.id} · {summary.files.toLocaleString()} files ·{" "}
            {formatBytes(summary.bytes)}
            {summary.skipped > 0 ? ` · ${summary.skipped} skipped` : ""}
          </span>
        ) : null}
        {message ? <span className="message">{message}</span> : null}
      </div>

      <main>
        <section className="browser">
          <div className="crumbs">
            {crumbs.map((crumb) => (
              <button key={crumb.value} onClick={() => setPath(crumb.value)}>
                {crumb.label}
              </button>
            ))}
          </div>
          <Treemap items={entries} onOpen={setPath} />
          <FileTable items={entries} onOpen={setPath} empty="Scan a folder to begin." />
        </section>

        <aside className="side">
          <div className="tabs">
            <button
              className={panel === "largest" ? "active" : ""}
              onClick={() => setPanel("largest")}
            >
              Largest files
            </button>
            <button
              className={panel === "dirs" ? "active" : ""}
              onClick={() => setPanel("dirs")}
            >
              Largest dirs
            </button>
            <button
              className={panel === "changes" ? "active" : ""}
              onClick={() => setPanel("changes")}
            >
              Changes
            </button>
            <button
              className={panel === "clean" ? "active" : ""}
              onClick={() => setPanel("clean")}
            >
              Clean up
            </button>
          </div>

          {panel === "clean" ? (
            <div className="clean">
              <label className="permanent-toggle">
                <input
                  type="checkbox"
                  checked={permanent}
                  onChange={(event) => setPermanent(event.target.checked)}
                />
                Permanently delete (skips the trash, cannot be undone)
              </label>
              <div className="hint">
                Custom rules: {diagnostics?.rulesPath ?? "rules.json in the app data folder"}
                {diagnostics
                  ? ` (${diagnostics.customRules} custom / ${diagnostics.totalRules} total${
                      diagnostics.rulesFileExists ? "" : ", file missing"
                    })`
                  : ""}
              </div>
              {findings.length === 0 ? (
                <div className="empty">No cleanup candidates in this scan.</div>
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
                        <span className="muted">{finding.ruleName}</span>
                        <button onClick={() => void clean(finding)}>Move to trash</button>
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
                  <span className={diff.netDelta >= 0 ? "up" : "down"}>
                    {diff.netDelta >= 0 ? "+" : "-"}
                    {formatBytes(Math.abs(diff.netDelta))} net
                  </span>
                </div>
                <div className="diff-stats">
                  <span>
                    added {diff.filesAdded} · {formatBytes(diff.addedBytes)}
                  </span>
                  <span>
                    removed {diff.filesRemoved} · {formatBytes(diff.removedBytes)}
                  </span>
                  <span>
                    grew {diff.filesGrew} · {formatBytes(diff.grewBytes)}
                  </span>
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
              <div className="empty">Need two scans to compare.</div>
            )
          ) : (
            <FileTable items={panelEntries} onOpen={setPath} empty="Nothing here yet." />
          )}
        </aside>
      </main>
    </div>
  );
}
