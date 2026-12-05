#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use mydisk_core::{
    scan, Cancel, CleanItem, CleanReport, DiffReport, Finding, Index, ScanOptions, ScanStatus,
    ScanSummary, ScannedEntry,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(Clone, Default)]
struct AppState {
    db_path: Arc<Mutex<Option<String>>>,
    cancel: Arc<Mutex<Option<Cancel>>>,
    scanning: Arc<AtomicBool>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ProgressEvent {
    seen: u64,
    bytes: u64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DoneEvent {
    scan_id: i64,
    files: u64,
    dirs: u64,
    bytes: u64,
    skipped: usize,
    elapsed_ms: u64,
    cancelled: bool,
}

/// Custom rules live next to the index file (the app data directory by default).
fn rules_path(state: &AppState) -> Option<std::path::PathBuf> {
    let db = state.db_path.lock().ok().and_then(|slot| slot.clone())?;
    Path::new(&db).parent().map(|directory| directory.join("rules.json"))
}

fn load_rules(state: &AppState) -> Result<Vec<mydisk_core::RuleSpec>, String> {
    let custom = match rules_path(state) {
        Some(path) if path.exists() => mydisk_core::load_custom_rules(&path)?,
        _ => Vec::new(),
    };

    Ok(mydisk_core::all_rules(&custom))
}

fn open_index(state: &AppState) -> Result<Index, String> {
    let path = state
        .db_path
        .lock()
        .map_err(|_| "state poisoned".to_string())?
        .clone()
        .ok_or_else(|| "no index yet — run a scan first".to_string())?;
    Index::open(Path::new(&path)).map_err(|error| error.to_string())
}

#[tauri::command]
fn default_db(app: AppHandle) -> Result<String, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    Ok(dir.join("mydisk.db").to_string_lossy().into_owned())
}

#[tauri::command]
fn open_db(state: State<'_, AppState>, db: String) -> Result<(), String> {
    Index::open(Path::new(&db)).map_err(|error| error.to_string())?;
    *state.db_path.lock().map_err(|_| "state poisoned".to_string())? = Some(db);
    Ok(())
}

#[tauri::command]
async fn scan_start(
    app: AppHandle,
    state: State<'_, AppState>,
    root: String,
    db: String,
) -> Result<i64, String> {
    if root.trim().is_empty() {
        return Err("scan root is required".to_string());
    }
    if state.scanning.swap(true, Ordering::SeqCst) {
        return Err("a scan is already running".to_string());
    }

    let cancel = Cancel::new();
    {
        *state.cancel.lock().map_err(|_| "state poisoned".to_string())? = Some(cancel.clone());
        *state.db_path.lock().map_err(|_| "state poisoned".to_string())? = Some(db.clone());
    }

    let scanning = state.scanning.clone();
    let scanning_task = scanning.clone();
    let handle = app.clone();

    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut index = Index::open(Path::new(&db)).map_err(|error| error.to_string())?;
        let options = ScanOptions::new(&root);
        let options_json = serde_json::to_string(&options).map_err(|error| error.to_string())?;
        let scan_id = index
            .begin_scan(Path::new(&root), &options_json)
            .map_err(|error| error.to_string())?;

        // One transaction for the whole scan: per-batch commits dominated the
        // run time before this.
        index.begin_bulk().map_err(|error| error.to_string())?;

        let mut write_error: Option<String> = None;
        let outcome = scan(
            &options,
            &cancel,
            |batch| {
                if write_error.is_none() {
                    if let Err(error) = index.write_entries(scan_id, batch) {
                        write_error = Some(error.to_string());
                    }
                }
            },
            |progress| {
                let _ = handle.emit(
                    "scan://progress",
                    ProgressEvent {
                        seen: progress.seen,
                        bytes: progress.bytes,
                    },
                );
            },
        );

        let outcome = match outcome {
            Ok(outcome) => outcome,
            Err(error) => {
                let _ = index.end_bulk();
                scanning_task.store(false, Ordering::SeqCst);
                return Err(error.to_string());
            }
        };

        if let Some(message) = write_error {
            let _ = index.end_bulk();
            scanning_task.store(false, Ordering::SeqCst);
            return Err(format!("index write failed: {message}"));
        }

        index
            .write_entries(scan_id, &outcome.dirs)
            .map_err(|error| error.to_string())?;
        let status = if outcome.stats.cancelled {
            ScanStatus::Cancelled
        } else {
            ScanStatus::Done
        };
        index
            .finish_scan(scan_id, status, &outcome.stats)
            .map_err(|error| error.to_string())?;
        index.end_bulk().map_err(|error| error.to_string())?;

        let _ = handle.emit(
            "scan://done",
            DoneEvent {
                scan_id,
                files: outcome.stats.files,
                dirs: outcome.stats.dirs,
                bytes: outcome.stats.bytes,
                skipped: outcome.stats.skipped.len(),
                elapsed_ms: outcome.stats.elapsed_ms,
                cancelled: outcome.stats.cancelled,
            },
        );

        scanning_task.store(false, Ordering::SeqCst);
        Ok(scan_id)
    })
    .await
    .map_err(|error| error.to_string())?;

    scanning.store(false, Ordering::SeqCst);
    result
}

#[tauri::command]
fn scan_cancel(state: State<'_, AppState>) -> bool {
    match state.cancel.lock() {
        Ok(cancel) => match cancel.as_ref() {
            Some(cancel) => {
                cancel.cancel();
                true
            }
            None => false,
        },
        Err(_) => false,
    }
}

#[tauri::command]
fn scans(state: State<'_, AppState>, limit: Option<usize>) -> Result<Vec<ScanSummary>, String> {
    open_index(state.inner())?
        .scans(limit.unwrap_or(20))
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn summary(state: State<'_, AppState>, scan_id: i64) -> Result<Option<ScanSummary>, String> {
    open_index(state.inner())?
        .summary(scan_id)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn top_files(
    state: State<'_, AppState>,
    scan_id: i64,
    limit: usize,
) -> Result<Vec<ScannedEntry>, String> {
    open_index(state.inner())?
        .top_files(scan_id, limit)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn largest_dirs(
    state: State<'_, AppState>,
    scan_id: i64,
    limit: usize,
) -> Result<Vec<ScannedEntry>, String> {
    open_index(state.inner())?
        .largest_dirs(scan_id, limit)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn duplicates(
    state: State<'_, AppState>,
    scan_id: i64,
    min_size: Option<u64>,
    limit: Option<usize>,
    include_caches: Option<bool>,
) -> Result<mydisk_core::DuplicateReport, String> {
    let options = mydisk_core::DuplicateOptions {
        min_size: min_size.unwrap_or(mydisk_core::DEFAULT_MIN_SIZE),
        max_groups: limit.unwrap_or(200),
        exclude: if include_caches.unwrap_or(false) {
            Vec::new()
        } else {
            mydisk_core::dupes::default_excludes()
        },
        ..mydisk_core::DuplicateOptions::default()
    };

    mydisk_core::find_duplicates(&open_index(state.inner())?, scan_id, &options)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn dupes_clean(
    state: State<'_, AppState>,
    scan_id: i64,
    min_size: Option<u64>,
    keep: Option<String>,
    dry_run: Option<bool>,
) -> Result<mydisk_core::CleanReport, String> {
    let keep = mydisk_core::KeepStrategy::parse(keep.as_deref().unwrap_or("oldest"))
        .ok_or_else(|| "unknown keep strategy".to_string())?;
    let dry_run = dry_run.unwrap_or(true);

    let mut index = open_index(state.inner())?;
    let options = mydisk_core::DuplicateOptions {
        min_size: min_size.unwrap_or(mydisk_core::DEFAULT_MIN_SIZE),
        ..mydisk_core::DuplicateOptions::default()
    };
    let report = mydisk_core::find_duplicates(&index, scan_id, &options)
        .map_err(|error| error.to_string())?;
    let plan = mydisk_core::plan_cleanup(&report, keep);

    let root = index
        .summary(scan_id)
        .map_err(|error| error.to_string())?
        .map(|summary| summary.root)
        .unwrap_or_default();

    let outcome = mydisk_core::apply(
        &root,
        &plan.items,
        dry_run,
        mydisk_core::deleter_for(mydisk_core::DeleteMode::Trash),
    );

    let root_label = root.to_string_lossy().into_owned();
    index
        .write_audit(
            if dry_run { "dupes.dry-run" } else { "dupes.apply" },
            &root_label,
            outcome.deleted_bytes,
            dry_run,
            if outcome.skipped.is_empty() { "ok" } else { "partial" },
            &format!(
                "keep={keep:?}, {} files, {} kept, {} skipped",
                outcome.deleted_files,
                plan.keep.len(),
                outcome.skipped.len()
            ),
        )
        .map_err(|error| error.to_string())?;

    Ok(outcome)
}

#[tauri::command]
fn children(
    state: State<'_, AppState>,
    scan_id: i64,
    parent: String,
) -> Result<Vec<ScannedEntry>, String> {
    open_index(state.inner())?
        .children(scan_id, Path::new(&parent))
        .map_err(|error| error.to_string())
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Diagnostics {
    db: Option<String>,
    rules_path: Option<String>,
    rules_file_exists: bool,
    total_rules: usize,
    custom_rules: usize,
}

#[tauri::command]
fn diagnostics(state: State<'_, AppState>) -> Diagnostics {
    let db = state.db_path.lock().ok().and_then(|slot| slot.clone());
    let rules = rules_path(state.inner());
    let exists = rules.as_deref().map(Path::exists).unwrap_or(false);
    let rules_path = rules.map(|path| path.to_string_lossy().into_owned());
    let total = load_rules(state.inner()).map(|rules| rules.len()).unwrap_or(0);

    Diagnostics {
        db,
        rules_path,
        rules_file_exists: exists,
        total_rules: total,
        custom_rules: total.saturating_sub(mydisk_core::builtin_rules().len()),
    }
}

#[tauri::command]
fn findings(state: State<'_, AppState>, scan_id: i64) -> Result<Vec<Finding>, String> {
    let index = open_index(state.inner())?;
    let rules = load_rules(state.inner())?;
    mydisk_core::findings(&index, scan_id, &rules).map_err(|error| error.to_string())
}

#[tauri::command]
fn clean_preview(
    state: State<'_, AppState>,
    scan_id: i64,
    root: String,
    min_age_days: u32,
    limit: usize,
) -> Result<Vec<CleanItem>, String> {
    let index = open_index(state.inner())?;
    mydisk_core::plan(&index, scan_id, Path::new(&root), min_age_days, limit)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn clean_apply(
    state: State<'_, AppState>,
    scan_id: i64,
    rule_id: String,
    root: String,
    min_age_days: u32,
    limit: usize,
    mode: Option<String>,
    confirm: Option<bool>,
) -> Result<CleanReport, String> {
    let rules = load_rules(state.inner())?;
    let rule = mydisk_core::rule_by_id(&rules, &rule_id)
        .ok_or_else(|| format!("unknown rule: {rule_id}"))?;

    let delete_mode = match mode.as_deref() {
        Some("permanent") => {
            if confirm != Some(true) {
                return Err("permanent deletion requires explicit confirmation".to_string());
            }
            mydisk_core::DeleteMode::Permanent
        }
        _ => mydisk_core::DeleteMode::Trash,
    };

    // The frontend may only clean a root the rule itself declared; otherwise a
    // compromised or buggy UI could point a low-risk rule at any directory.
    let target = Path::new(&root);
    let allowed = mydisk_core::rule_roots(rule);
    if !allowed.iter().any(|candidate| candidate == target) {
        return Err("root is not one of this rule's roots".to_string());
    }

    let mut index = open_index(state.inner())?;
    let items = mydisk_core::plan(&index, scan_id, target, min_age_days, limit)
        .map_err(|error| error.to_string())?;
    let report = mydisk_core::apply(target, &items, false, mydisk_core::deleter_for(delete_mode));

    index
        .write_audit(
            "clean.apply",
            &root,
            report.deleted_bytes,
            false,
            if report.skipped.is_empty() { "ok" } else { "partial" },
            &format!(
                "{} files, {} skipped, mode={delete_mode:?}",
                report.deleted_files,
                report.skipped.len()
            ),
        )
        .map_err(|error| error.to_string())?;

    Ok(report)
}

#[tauri::command]
fn export_csv(state: State<'_, AppState>, scan_id: i64, path: String) -> Result<usize, String> {
    let index = open_index(state.inner())?;
    let files = index
        .top_files(scan_id, 10_000)
        .map_err(|error| error.to_string())?;

    let mut output = String::from("path,size,kind,mtime
");
    for entry in &files {
        let escaped = entry.path.to_string_lossy().replace('"', "\"\"");
        output.push_str(&format!(
            "\"{}\",{},{},{}
",
            escaped,
            entry.size,
            entry.kind.as_str(),
            entry.mtime.unwrap_or(0)
        ));
    }

    std::fs::write(&path, output).map_err(|error| error.to_string())?;
    Ok(files.len())
}

#[tauri::command]
fn diff(
    state: State<'_, AppState>,
    from: i64,
    to: i64,
    limit: Option<usize>,
) -> Result<DiffReport, String> {
    open_index(state.inner())?
        .diff(from, to, limit.unwrap_or(20))
        .map_err(|error| error.to_string())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            default_db,
            open_db,
            scan_start,
            scan_cancel,
            scans,
            summary,
            top_files,
            largest_dirs,
            children,
            duplicates,
            dupes_clean,
            diff,
            diagnostics,
            export_csv,
            findings,
            clean_preview,
            clean_apply
        ])
        .run(tauri::generate_context!())?;
    Ok(())
}
