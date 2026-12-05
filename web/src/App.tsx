import { useEffect, useMemo, useRef, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { api, events } from "./api";
import { FileTable } from "./FileTable";
import { Treemap, formatBytes } from "./Treemap";
import {
  IconDisk,
  IconEmpty,
  IconFolder,
  IconScan,
  IconSettings,
  IconStop,
  IconTrash,
} from "./Icons";
import { LANGUAGES, detectLang, translator, type Lang, type Translate } from "./i18n";
import type {
  Diagnostics,
  DiffReport,
  DuplicateReport,
  Finding,
  ScanProgress,
  ScanSummary,
  ScannedEntry,
} from "./types";

type Panel = "largest" | "dirs" | "changes" | "clean" | "dupes";
type Theme = "system" | "light" | "dark";

export default function App() {
  const [theme, setTheme] = useState<Theme>(
    () => (localStorage.getItem("mydisk:theme") as Theme | null) ?? "system",
  );
  const [lang, setLang] = useState<Lang>(() => detectLang());
  const [settingsOpen, setSettingsOpen] = useState(false);

  const t = useMemo(() => translator(lang), [lang]);
  const tRef = useRef<Translate>(t);
  tRef.current = t;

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
  const [dupes, setDupes] = useState<DuplicateReport | null>(null);
  const [dupesBusy, setDupesBusy] = useState(false);
  const [dupesMinSize, setDupesMinSize] = useState(1024 * 1024);
  const [dupesKeep, setDupesKeep] = useState("oldest");
  const [dupesIncludeCaches, setDupesIncludeCaches] = useState(false);
  const [permanent, setPermanent] = useState(false);
  const [diagnostics, setDiagnostics] = useState<Diagnostics | null>(null);
  const [progress, setProgress] = useState<ScanProgress | null>(null);
  const [scanning, setScanning] = useState(false);
  const [message, setMessage] = useState("");

  useEffect(() => {
    localStorage.setItem("mydisk:theme", theme);
    const media = window.matchMedia("(prefers-color-scheme: light)");
    const apply = () => {
      const resolved = theme === "system" ? (media.matches ? "light" : "dark") : theme;
      document.documentElement.dataset.theme = resolved;
    };
    apply();
    media.addEventListener("change", apply);
    return () => media.removeEventListener("change", apply);
  }, [theme]);

  useEffect(() => {
    localStorage.setItem("mydisk:lang", lang);
    document.documentElement.lang = lang;
  }, [lang]);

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
          tRef.current("messageScanDone", {
            id: done.scanId,
            files: done.files.toLocaleString(),
            ms: done.elapsedMs,
          }),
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

    if (panel === "dupes") {
      setDupes(null);
    } else if (panel === "largest") {
      void api.topFiles(scanId).then(setPanelEntries);
    } else if (panel === "dirs") {
      void api.largestDirs(scanId).then(setPanelEntries);
    } else if (panel === "clean") {
      void api
        .findings(scanId)
        .then(setFindings)
        .catch((error) => {
          setFindings([]);
          setMessage(tRef.current("messageFindings", { error: String(error) }));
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

  const browse = async () => {
    try {
      const selected = await open({ directory: true, multiple: false });
      if (typeof selected === "string") {
        setRoot(selected);
      }
    } catch (error) {
      setMessage(String(error));
    }
  };

  const exportCsv = async () => {
    if (scanId === null) return;
    try {
      const target = await save({
        defaultPath: "mydisk-report.csv",
        filters: [{ name: "CSV", extensions: ["csv"] }],
      });
      if (!target) return;
      const count = await api.exportCsv(scanId, target);
      setMessage(t("exportDone", { count }));
    } catch (error) {
      setMessage(String(error));
    }
  };

  const reveal = async () => {
    if (!path) return;
    try {
      await revealItemInDir(path);
    } catch (error) {
      setMessage(String(error));
    }
  };

  const clean = async (finding: Finding) => {
    if (scanId === null) return;
    const confirmed = window.confirm(
      t(permanent ? "confirmPermanent" : "confirmTrash", {
        files: finding.files,
        size: formatBytes(finding.bytes),
        path: finding.root,
      }),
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
      const skipped =
        report.skipped.length > 0
          ? t("messageSkipped", { files: report.skipped.length })
          : "";
      setMessage(
        t(permanent ? "messageDeleted" : "messageMoved", {
          files: report.deletedFiles,
          size: formatBytes(report.deletedBytes),
        }) + skipped,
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
            <small>{t("tagline")}</small>
          </div>
        </div>

        <div className="path-field">
          <IconFolder width={14} height={14} />
          <input
            value={root}
            placeholder={t("pathPlaceholder")}
            onChange={(event) => setRoot(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter") void startScan();
            }}
          />
        </div>

        <button className="ghost" onClick={() => void browse()}>
          <IconFolder width={14} height={14} />
          {t("browse")}
        </button>

        <button className="primary" onClick={() => void startScan()} disabled={scanning}>
          {scanning ? <IconStop width={14} height={14} /> : <IconScan width={14} height={14} />}
          {scanning ? t("scanning") : t("scan")}
        </button>
        <button className="ghost" onClick={() => void api.scanCancel()} disabled={!scanning}>
          {t("cancel")}
        </button>
        <button className="ghost" onClick={() => void exportCsv()} disabled={!summary}>
          {t("export")}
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

        <button className="ghost icon-only" onClick={() => setSettingsOpen(true)} title={t("settings")}>
          <IconSettings width={16} height={16} />
        </button>
      </header>

      <div className="status">
        <span className="path">{db}</span>
        {scanning ? (
          <>
            <div className="progress">
              <span />
            </div>
            <span>
              {progress ? `${progress.seen.toLocaleString()} entries` : t("rulesLoading")}
            </span>
          </>
        ) : null}
        {message ? <span className="message">{message}</span> : null}
      </div>

      <div className="stats">
        <div className="stat">
          <div className="label">{t("totalSize")}</div>
          <div className="value">{summary ? formatBytes(summary.bytes) : "—"}</div>
          <div className="sub">{scanned ?? t("noScanYet")}</div>
        </div>
        <div className="stat">
          <div className="label">{t("files")}</div>
          <div className="value">{summary ? summary.files.toLocaleString() : "—"}</div>
          <div className="sub">{summary ? `scan #${summary.id}` : t("runAScan")}</div>
        </div>
        <div className="stat">
          <div className="label">{t("directories")}</div>
          <div className="value">{summary ? summary.dirs.toLocaleString() : "—"}</div>
          <div className="sub">{summary?.status ?? t("idle")}</div>
        </div>
        <div className="stat">
          <div className="label">{t("skipped")}</div>
          <div className="value">{summary ? summary.skipped.toLocaleString() : "—"}</div>
          <div className="sub">{summary?.skipped ? t("permissionDenied") : t("allReadable")}</div>
        </div>
      </div>

      <main>
        <section className="card browser">
          <div className="card-header">
            <div className="crumbs">
              {crumbs.map((crumb, index) => (
                <span
                  key={crumb.value}
                  style={{ display: "inline-flex", alignItems: "center", gap: 4 }}
                >
                  {index > 0 ? <span className="sep">/</span> : null}
                  <button onClick={() => setPath(crumb.value)}>{crumb.label}</button>
                </span>
              ))}
              {crumbs.length === 0 ? <span className="hint">—</span> : null}
            </div>
            <button className="ghost icon-only" onClick={() => void reveal()} title={t("reveal")}>
              <IconReveal />
            </button>
          </div>

          <Treemap items={entries} onOpen={setPath} />
          <div className="table-wrap">
            <FileTable
              items={entries}
              onOpen={setPath}
              empty={t("emptyRoot")}
              t={t}
              onReveal={(target) => void revealItemInDir(target).catch((error) => setMessage(String(error)))}
            />
          </div>
        </section>

        <aside className="card">
          <div className="tabs">
            <button
              className={panel === "largest" ? "active" : ""}
              onClick={() => setPanel("largest")}
            >
              {t("tabFiles")}
            </button>
            <button className={panel === "dirs" ? "active" : ""} onClick={() => setPanel("dirs")}>
              {t("tabFolders")}
            </button>
            <button
              className={panel === "changes" ? "active" : ""}
              onClick={() => setPanel("changes")}
            >
              {t("tabChanges")}
            </button>
            <button className={panel === "dupes" ? "active" : ""} onClick={() => setPanel("dupes")}>
              {t("tabDuplicates")}
            </button>
            <button className={panel === "clean" ? "active" : ""} onClick={() => setPanel("clean")}>
              {t("tabClean")}
            </button>
          </div>

          <div className="side-body">
            {panel === "dupes" ? (
              <div className="dupes">
                <div className="dupes-toolbar">
                  <label>
                    {t("minSize")}
                    <select
                      value={dupesMinSize}
                      onChange={(event) => setDupesMinSize(Number(event.target.value))}
                    >
                      <option value={1024}>1 KB</option>
                      <option value={1024 * 1024}>1 MB</option>
                      <option value={10 * 1024 * 1024}>10 MB</option>
                      <option value={100 * 1024 * 1024}>100 MB</option>
                    </select>
                  </label>
                  <label>
                    {t("keepStrategy")}
                    <select value={dupesKeep} onChange={(event) => setDupesKeep(event.target.value)}>
                      <option value="oldest">{t("keepOldest")}</option>
                      <option value="newest">{t("keepNewest")}</option>
                      <option value="shortest">{t("keepShortest")}</option>
                    </select>
                  </label>
                  <label className="check">
                    <input
                      type="checkbox"
                      checked={dupesIncludeCaches}
                      onChange={(event) => setDupesIncludeCaches(event.target.checked)}
                    />
                    {t("includeCaches")}
                  </label>
                  <button
                    className="primary"
                    disabled={dupesBusy || scanId === null}
                    onClick={() => {
                      if (scanId === null) return;
                      setDupesBusy(true);
                      api
                        .duplicates(scanId, dupesMinSize, dupesIncludeCaches)
                        .then(setDupes)
                        .catch((error) => setMessage(String(error)))
                        .finally(() => setDupesBusy(false));
                    }}
                  >
                    {dupesBusy ? t("scanning") : t("scanDuplicates")}
                  </button>
                  <button
                    className="danger"
                    disabled={dupesBusy || scanId === null || !dupes || dupes.groups.length === 0}
                    onClick={() => {
                      if (scanId === null || !dupes) return;
                      setDupesBusy(true);
                      api
                        .dupesClean(scanId, dupesMinSize, dupesKeep, true)
                        .then((preview) => {
                          const removed = preview.deletedFiles;
                          const kept = dupes.groups.length;
                          if (removed === 0) {
                            setMessage(t("duplicatesEmpty"));
                            return;
                          }
                          if (
                            !window.confirm(
                              t("cleanDuplicatesConfirm", {
                                files: removed,
                                size: formatBytes(preview.deletedBytes),
                                kept,
                              }),
                            )
                          ) {
                            return;
                          }
                          return api
                            .dupesClean(scanId, dupesMinSize, dupesKeep, false)
                            .then((report) => {
                              setMessage(
                                t("cleanDuplicatesDone", {
                                  files: report.deletedFiles,
                                  size: formatBytes(report.deletedBytes),
                                }),
                              );
                              setPanel("dupes");
                              setDupes(null);
                            });
                        })
                        .catch((error) => setMessage(String(error)))
                        .finally(() => setDupesBusy(false));
                    }}
                  >
                    {t("cleanDuplicates")}
                  </button>
                </div>

                {dupes ? (
                  <>
                    <div className="hint">
                      {t("duplicatesSummary", {
                        groups: dupes.groups.length,
                        files: dupes.groups.reduce((sum, group) => sum + group.files.length, 0),
                        size: formatBytes(dupes.wastedBytes),
                      })}
                      {dupes.truncated ? ` · ${t("duplicatesTruncated")}` : ""}
                    </div>

                    {dupes.groups.length === 0 ? (
                      <div className="empty">{t("duplicatesEmpty")}</div>
                    ) : (
                      <ul className="dupe-groups">
                        {dupes.groups.map((group) => (
                          <li key={group.hash}>
                            <header>
                              <strong>{formatBytes(group.size)}</strong>
                              <span className="muted">× {group.files.length}</span>
                              <span className="chip">{t("frees", { size: formatBytes(group.wastedBytes) })}</span>
                            </header>
                            <ul>
                              {group.files.map((file) => (
                                <li key={file.path}>
                                  <span className="path" title={file.path}>
                                    {file.path}
                                  </span>
                                  <button
                                    className="ghost small"
                                    title={t("reveal")}
                                    onClick={() =>
                                      void revealItemInDir(file.path).catch((error) =>
                                        setMessage(String(error)),
                                      )
                                    }
                                  >
                                    {t("revealShort")}
                                  </button>
                                </li>
                              ))}
                            </ul>
                          </li>
                        ))}
                      </ul>
                    )}
                  </>
                ) : null}
              </div>
            ) : panel === "clean" ? (
              <div className="clean">
                <div className="clean-options">
                  <label className="permanent-toggle">
                    <input
                      type="checkbox"
                      checked={permanent}
                      onChange={(event) => setPermanent(event.target.checked)}
                    />
                    {t("permanentDelete")}
                  </label>
                  <div className="hint" title={diagnostics?.rulesPath ?? undefined}>
                    {t("rulesLabel")}: {diagnostics?.rulesPath ?? t("rulesLoading")}
                    {diagnostics
                      ? ` · ${diagnostics.customRules} / ${diagnostics.totalRules}`
                      : ""}
                  </div>
                </div>

                {findings.length === 0 ? (
                  <div className="empty">
                    <IconEmpty />
                    <span>{t("emptyClean")}</span>
                  </div>
                ) : (
                  <ul className="findings">
                    {findings.map((finding) => (
                      <li key={`${finding.ruleId}-${finding.root}`}>
                        <div className="finding-head">
                          <span className={`risk ${finding.risk}`}>
                            {t(
                              finding.risk === "low"
                                ? "riskLow"
                                : finding.risk === "medium"
                                  ? "riskMedium"
                                  : "riskHigh",
                            )}
                          </span>
                          <strong>{formatBytes(finding.bytes)}</strong>
                          <span className="muted">
                            {finding.files} {t("files")}
                          </span>
                        </div>
                        <div className="finding-path" title={finding.root}>
                          {finding.root}
                        </div>
                        <div className="finding-foot">
                          <span className="rule">{finding.ruleName}</span>
                          <button onClick={() => void clean(finding)}>
                            <IconTrash width={13} height={13} />
                            {permanent ? t("delete") : t("trash")}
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
                      <div className="k">{t("added")}</div>
                      <div className="v">{formatBytes(diff.addedBytes)}</div>
                    </div>
                    <div>
                      <div className="k">{t("removed")}</div>
                      <div className="v">{formatBytes(diff.removedBytes)}</div>
                    </div>
                    <div>
                      <div className="k">{t("grew")}</div>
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
                  <span>{t("emptyChanges")}</span>
                </div>
              )
            ) : (
              <FileTable
                items={panelEntries}
                onOpen={setPath}
                empty={panel === "dirs" ? t("emptyFolders") : t("emptyFiles")}
                t={t}
                onReveal={(target) => void revealItemInDir(target).catch((error) => setMessage(String(error)))}
              />
            )}
          </div>
        </aside>
      </main>

      {settingsOpen ? (
        <div className="modal-backdrop" onClick={() => setSettingsOpen(false)}>
          <div className="modal" onClick={(event) => event.stopPropagation()}>
            <h2>{t("settings")}</h2>

            <div className="field">
              <label>{t("theme")}</label>
              <div className="seg">
                {(["system", "light", "dark"] as Theme[]).map((value) => (
                  <button
                    key={value}
                    className={theme === value ? "active" : ""}
                    onClick={() => setTheme(value)}
                  >
                    {t(
                      value === "system"
                        ? "themeSystem"
                        : value === "light"
                          ? "themeLight"
                          : "themeDark",
                    )}
                  </button>
                ))}
              </div>
            </div>

            <div className="field">
              <label>{t("language")}</label>
              <div className="seg">
                {LANGUAGES.map((item) => (
                  <button
                    key={item.id}
                    className={lang === item.id ? "active" : ""}
                    onClick={() => setLang(item.id)}
                  >
                    {item.label}
                  </button>
                ))}
              </div>
            </div>

            <footer>
              <button onClick={() => setSettingsOpen(false)}>{t("close")}</button>
            </footer>
          </div>
        </div>
      ) : null}
    </div>
  );
}

function IconReveal() {
  return (
    <svg
      width={15}
      height={15}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={2}
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      <path d="M14 4h6v6" />
      <path d="M20 4 11 13" />
      <path d="M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5" />
    </svg>
  );
}
