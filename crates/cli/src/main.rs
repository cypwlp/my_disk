//! Headless scanner/reporter. Same core as the desktop shell, so anything this
//! CLI can do is safe to trust (and to run in CI).

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use mydisk_core::dupes::{plan_cleanup, KeepStrategy};
use mydisk_core::{scan, Cancel, Index, ScanOptions, ScanStatus, ScannedEntry};

const DEFAULT_DB: &str = "mydisk.db";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "help" || args[0] == "--help" || args[0] == "-h" {
        usage();
        return ExitCode::SUCCESS;
    }

    let result = match args[0].as_str() {
        "scan" => cmd_scan(&args[1..]),
        "top" => cmd_top(&args[1..]),
        "dirs" => cmd_dirs(&args[1..]),
        "diff" => cmd_diff(&args[1..]),
        "clean" => cmd_clean(&args[1..]),
        "dupes" => cmd_dupes(&args[1..]),
        "summary" => cmd_summary(&args[1..]),
        other => Err(format!("unknown command: {other}")),
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn usage() {
    println!(
        "mydisk — disk scanner (P1: read-only)\n\n\
         USAGE:\n\
         \x20 mydisk scan <path> [--db <file>]\n\
         \x20 mydisk top       [--db <file>] [--scan <id>] [--limit <n>]\n\
         \x20 mydisk dirs      [--db <file>] [--scan <id>] [--limit <n>]\n\
         \x20 mydisk summary   [--db <file>] [--scan <id>]\n\n\
         The scanner never deletes anything. Index files default to ./mydisk.db."
    );
}

/// Flags that never take a value. Without this list `--apply --permanent` would
/// parse `--permanent` as the value of `--apply` (and a destructive command
/// would silently run in the wrong mode).
const SWITCHES: &[&str] = &["apply", "permanent", "confirm-permanent", "no-default-excludes"];

#[derive(Debug)]
struct Args {
    positional: Vec<String>,
    flags: Vec<(String, String)>,
    switches: Vec<String>,
}

fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut positional = Vec::new();
    let mut flags = Vec::new();
    let mut switches = Vec::new();
    let mut index = 0;

    while index < args.len() {
        let arg = &args[index];
        if let Some(name) = arg.strip_prefix("--") {
            if SWITCHES.contains(&name) {
                switches.push(name.to_string());
                index += 1;
                continue;
            }

            let value = args
                .get(index + 1)
                .filter(|value| !value.starts_with("--"))
                .ok_or_else(|| format!("--{name} needs a value"))?;
            flags.push((name.to_string(), value.clone()));
            index += 2;
        } else {
            positional.push(arg.clone());
            index += 1;
        }
    }

    Ok(Args {
        positional,
        flags,
        switches,
    })
}

impl Args {
    fn flag(&self, name: &str) -> Option<&str> {
        self.flags
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    fn switch(&self, name: &str) -> bool {
        self.switches.iter().any(|key| key == name)
    }

    fn db(&self) -> PathBuf {
        PathBuf::from(self.flag("db").unwrap_or(DEFAULT_DB))
    }

    fn limit(&self) -> usize {
        self.flag("limit")
            .and_then(|value| value.parse().ok())
            .unwrap_or(20)
    }

    fn scan_id(&self, index: &Index) -> Result<i64, String> {
        match self.flag("scan") {
            Some(value) => value
                .parse()
                .map_err(|_| format!("invalid --scan value: {value}")),
            None => index
                .latest_scan_id()
                .map_err(|err| err.to_string())?
                .ok_or_else(|| "no scans in this database yet".to_string()),
        }
    }
}

fn load_rules(parsed: &Args) -> Result<Vec<mydisk_core::RuleSpec>, String> {
    let custom = match parsed.flag("rules") {
        Some(path) => mydisk_core::load_custom_rules(Path::new(path))?,
        None => Vec::new(),
    };
    Ok(mydisk_core::all_rules(&custom))
}

fn cmd_scan(args: &[String]) -> Result<(), String> {
    let parsed = parse_args(args)?;
    let root = parsed
        .positional
        .first()
        .ok_or_else(|| "scan needs a path".to_string())?;
    let root = Path::new(root);
    if !root.exists() {
        return Err(format!("path does not exist: {}", root.display()));
    }

    let db = parsed.db();
    let mut index = Index::open(&db).map_err(|err| err.to_string())?;

    if let Some(hours) = parsed.flag("if-stale") {
        let hours: i64 = hours
            .parse()
            .map_err(|_| format!("invalid --if-stale value: {hours}"))?;
        if let Some(previous) = index
            .latest_scan_for_root(root)
            .map_err(|err| err.to_string())?
        {
            let finished = previous.finished_at.unwrap_or(previous.started_at);
            if mydisk_core::index::now_secs() - finished < hours * 3_600 {
                println!(
                    "scan #{} of {} is fresh (< {hours}h); skipping",
                    previous.id,
                    previous.root.display()
                );
                return Ok(());
            }
        }
    }

    let batch_size = parsed
        .flag("batch")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(16_384);
    let threads = parsed
        .flag("threads")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);
    let options = ScanOptions::new(root)
        .with_batch_size(batch_size)
        .with_threads(threads);
    let options_json = serde_json::to_string(&options).map_err(|err| err.to_string())?;
    let scan_id = index
        .begin_scan(root, &options_json)
        .map_err(|err| err.to_string())?;
    index.begin_bulk().map_err(|err| err.to_string())?;

    let cancel = Cancel::new();
    let started = Instant::now();
    let mut last_print = Instant::now();

    let outcome = scan(
        &options,
        &cancel,
        |batch| {
            index
                .write_entries(scan_id, batch)
                .expect("index write failed");
        },
        |progress| {
            if last_print.elapsed().as_millis() >= 200 {
                eprint!(
                    "\r  {} entries · {} · {:?}  ",
                    progress.seen,
                    human(progress.bytes),
                    started.elapsed().as_secs()
                );
                last_print = Instant::now();
            }
        },
    )
    .map_err(|err| {
        let _ = index.end_bulk();
        err.to_string()
    })?;

    index
        .write_entries(scan_id, &outcome.dirs)
        .map_err(|err| {
            let _ = index.end_bulk();
            err.to_string()
        })?;
    let status = if outcome.stats.cancelled {
        ScanStatus::Cancelled
    } else {
        ScanStatus::Done
    };
    index
        .finish_scan(scan_id, status, &outcome.stats)
        .map_err(|err| err.to_string())?;
    index.end_bulk().map_err(|err| err.to_string())?;

    eprintln!();
    println!(
        "scan #{scan_id} {} · {} files · {} dirs · {} · {} skipped · {} ms",
        status.as_str(),
        outcome.stats.files,
        outcome.stats.dirs,
        human(outcome.stats.bytes),
        outcome.stats.skipped.len(),
        outcome.stats.elapsed_ms
    );
    println!("index: {}", db.display());
    Ok(())
}

fn cmd_top(args: &[String]) -> Result<(), String> {
    let parsed = parse_args(args)?;
    let index = Index::open(&parsed.db()).map_err(|err| err.to_string())?;
    let scan_id = parsed.scan_id(&index)?;
    let rows = index
        .top_files(scan_id, parsed.limit())
        .map_err(|err| err.to_string())?;
    print_rows(&format!("scan #{scan_id} — largest files"), &rows);
    Ok(())
}

fn cmd_dirs(args: &[String]) -> Result<(), String> {
    let parsed = parse_args(args)?;
    let index = Index::open(&parsed.db()).map_err(|err| err.to_string())?;
    let scan_id = parsed.scan_id(&index)?;
    let rows = index
        .largest_dirs(scan_id, parsed.limit())
        .map_err(|err| err.to_string())?;
    print_rows(&format!("scan #{scan_id} — largest directories"), &rows);
    Ok(())
}

fn cmd_clean(args: &[String]) -> Result<(), String> {
    let parsed = parse_args(args)?;
    let mut index = Index::open(&parsed.db()).map_err(|err| err.to_string())?;
    let scan_id = parsed.scan_id(&index)?;
    let rules = load_rules(&parsed)?;

    if let Some(rule_id) = parsed.flag("rule") {
        let rule = mydisk_core::rule_by_id(&rules, rule_id)
            .ok_or_else(|| format!("unknown rule: {rule_id}"))?;
        let roots = mydisk_core::rule_roots(rule);
        if roots.is_empty() {
            return Err(format!("rule {rule_id} has no existing roots on this machine"));
        }

        let apply = parsed.switch("apply");
        let mode = if parsed.switch("permanent") {
            if !parsed.switch("confirm-permanent") {
                return Err("--permanent also requires --confirm-permanent".to_string());
            }
            mydisk_core::DeleteMode::Permanent
        } else {
            mydisk_core::DeleteMode::Trash
        };
        let limit = parsed.limit().max(1);
        let mut total_files = 0u64;
        let mut total_bytes = 0u64;
        let mut skipped = 0usize;

        for root in roots {
            let items = mydisk_core::plan(&index, scan_id, &root, rule.min_age_days, limit)
                .map_err(|err| err.to_string())?;
            let report = mydisk_core::apply(&root, &items, !apply, mydisk_core::deleter_for(mode));

            index
                .write_audit(
                    if apply { "clean.apply" } else { "clean.dry-run" },
                    &root.to_string_lossy(),
                    report.deleted_bytes,
                    !apply,
                    "ok",
                    &format!("{} files, mode={mode:?}", report.deleted_files),
                )
                .map_err(|err| err.to_string())?;

            total_files += report.deleted_files;
            total_bytes += report.deleted_bytes;
            skipped += report.skipped.len();
        }

        println!(
            "{} · {} files · {} · {} skipped",
            match (apply, mode) {
                (false, _) => "dry-run",
                (true, mydisk_core::DeleteMode::Permanent) => "permanently deleted",
                (true, mydisk_core::DeleteMode::Trash) => "moved to trash",
            },
            total_files,
            human(total_bytes),
            skipped
        );
        return Ok(());
    }

    let findings =
        mydisk_core::findings(&index, scan_id, &rules).map_err(|err| err.to_string())?;
    if findings.is_empty() {
        println!("No cleanup findings in scan #{scan_id}.");
        return Ok(());
    }

    println!("scan #{scan_id} — cleanup candidates");
    for finding in &findings {
        println!(
            "  {:<10} {:>10} {:>7} files  {:<22} {}",
            finding.risk.as_str(),
            human(finding.bytes),
            finding.files,
            finding.rule_id,
            finding.root.display()
        );
    }
    println!("
  apply one rule with: mydisk clean --rule <id> --apply");
    Ok(())
}

fn cmd_diff(args: &[String]) -> Result<(), String> {
    let parsed = parse_args(args)?;
    let index = Index::open(&parsed.db()).map_err(|err| err.to_string())?;

    let to = match parsed.flag("to") {
        Some(value) => value
            .parse()
            .map_err(|_| format!("invalid --to value: {value}"))?,
        None => index
            .latest_scan_id()
            .map_err(|err| err.to_string())?
            .ok_or_else(|| "no scans in this database yet".to_string())?,
    };
    let from = match parsed.flag("from") {
        Some(value) => value
            .parse()
            .map_err(|_| format!("invalid --from value: {value}"))?,
        None => index
            .previous_scan_id(to)
            .map_err(|err| err.to_string())?
            .ok_or_else(|| "need at least two scans to diff".to_string())?,
    };

    let report = index
        .diff(from, to, parsed.limit())
        .map_err(|err| err.to_string())?;

    println!("scan #{from} -> #{to}");
    println!("  net      {}", human_signed(report.net_delta));
    println!("  added    {} files, {}", report.files_added, human(report.added_bytes));
    println!("  removed  {} files, {}", report.files_removed, human(report.removed_bytes));
    println!("  grew     {} files, {}", report.files_grew, human(report.grew_bytes));
    println!("  shrank   {} files, {}", report.files_shrank, human(report.shrank_bytes));

    print_changes("grown the most", &report.top_grew);
    print_changes("shrunk the most", &report.top_shrank);
    print_changes("new files", &report.top_added);
    print_changes("deleted files", &report.top_removed);
    Ok(())
}

fn print_changes(title: &str, changes: &[mydisk_core::EntryChange]) {
    if changes.is_empty() {
        return;
    }
    println!("
  {title}:");
    for change in changes {
        println!("    {:>+12}  {}", change.delta, change.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Args {
        parse_args(&values.iter().map(|value| value.to_string()).collect::<Vec<_>>()).unwrap()
    }

    #[test]
    fn boolean_switches_do_not_consume_the_next_flag() {
        let parsed = args(&["--apply", "--permanent"]);
        assert!(parsed.switch("apply"));
        assert!(parsed.switch("permanent"));
        assert!(!parsed.switch("confirm-permanent"));
        assert!(parsed.flag("apply").is_none());
    }

    #[test]
    fn value_flags_still_work() {
        let parsed = args(&["--db", "x.db", "--limit", "5", "--confirm-permanent"]);
        assert_eq!(parsed.flag("db"), Some("x.db"));
        assert_eq!(parsed.limit(), 5);
        assert!(parsed.switch("confirm-permanent"));
    }

    #[test]
    fn a_value_flag_followed_by_another_flag_is_an_error() {
        let error = parse_args(&["--db".into()]).unwrap_err();
        assert!(error.contains("needs a value"));
    }
}

fn human_signed(bytes: i64) -> String {
    let sign = if bytes < 0 { "-" } else { "+" };
    format!("{sign}{}", human(bytes.unsigned_abs()))
}

fn cmd_summary(args: &[String]) -> Result<(), String> {
    let parsed = parse_args(args)?;
    let index = Index::open(&parsed.db()).map_err(|err| err.to_string())?;
    let scan_id = parsed.scan_id(&index)?;
    let summary = index
        .summary(scan_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("scan #{scan_id} not found"))?;
    println!("scan #{}", summary.id);
    println!("  root      {}", summary.root.display());
    println!("  status    {}", summary.status);
    println!("  files     {}", summary.files);
    println!("  dirs      {}", summary.dirs);
    println!("  size      {}", human(summary.bytes));
    println!("  skipped   {}", summary.skipped);
    Ok(())
}

fn print_rows(title: &str, rows: &[ScannedEntry]) {
    println!("{title}");
    for (position, row) in rows.iter().enumerate() {
        println!(
            "{:>3}. {:>10}  {}",
            position + 1,
            human(row.size),
            row.path.display()
        );
    }
}

fn cmd_dupes(args: &[String]) -> Result<(), String> {
    let parsed = parse_args(args)?;
    let mut index = Index::open(&parsed.db()).map_err(|err| err.to_string())?;
    let scan_id = parsed.scan_id(&index)?;

    let min_size = parsed
        .flag("min-size")
        .map(|value| {
            value
                .parse::<u64>()
                .map_err(|_| format!("invalid --min-size value: {value}"))
        })
        .transpose()?
        .unwrap_or(mydisk_core::DEFAULT_MIN_SIZE);

    let mut exclude = if parsed.switch("no-default-excludes") {
        Vec::new()
    } else {
        mydisk_core::dupes::default_excludes()
    };

    if let Some(extra) = parsed.flag("exclude") {
        exclude.extend(
            extra
                .split(',')
                .map(|name| name.trim().to_string())
                .filter(|name| !name.is_empty()),
        );
    }

    let report = mydisk_core::find_duplicates(
        &index,
        scan_id,
        &mydisk_core::DuplicateOptions {
            min_size,
            max_groups: parsed.limit(),
            exclude: exclude.clone(),
            ..mydisk_core::DuplicateOptions::default()
        },
    )
    .map_err(|err| err.to_string())?;

    println!(
        "scan #{scan_id} — duplicate files ({} groups, {} reclaimable)",
        report.groups.len(),
        human(report.wasted_bytes)
    );

    if report.groups.is_empty() {
        println!("  none at or above {min_size} bytes");
        if !exclude.is_empty() {
            println!("  skipping: {}", exclude.join(", "));
        }
        return Ok(());
    }

    if !exclude.is_empty() {
        println!("  skipping: {}", exclude.join(", "));
    }

    for (position, group) in report.groups.iter().enumerate() {
        println!(
            "{:>3}. {:>10} x {}  blake3 {}  (frees {})",
            position + 1,
            human(group.size),
            group.files.len(),
            &group.hash[..12.min(group.hash.len())],
            human(group.wasted_bytes)
        );
        for file in &group.files {
            println!("       {}", file.path);
        }
    }

    if report.hash_hits > 0 {
        println!(
            "  hash cache: {} hit(s), {} file(s) hashed",
            report.hash_hits, report.hashed_full
        );
    }

    if report.truncated {
        println!("  (truncated - lower --min-size or raise --limit for more)");
    }

    let keep = KeepStrategy::parse(parsed.flag("keep").unwrap_or("oldest"))
        .ok_or_else(|| "invalid --keep value (oldest|newest|shortest)".to_string())?;
    let plan = plan_cleanup(&report, keep);
    let apply = parsed.switch("apply");

    println!(
        "
keep strategy: {keep:?} - {} files would be removed ({}), {} kept",
        plan.items.len(),
        human(plan.bytes),
        plan.keep.len()
    );

    if !apply {
        for item in plan.items.iter().take(parsed.limit()) {
            println!("  would remove {}", item.path.display());
        }
        println!("dry-run only - add --apply to move them to the recycle bin");
        return Ok(());
    }

    let mode = if parsed.switch("permanent") {
        if !parsed.switch("confirm-permanent") {
            return Err("--permanent also requires --confirm-permanent".to_string());
        }
        mydisk_core::DeleteMode::Permanent
    } else {
        mydisk_core::DeleteMode::Trash
    };

    let root = index
        .summary(scan_id)
        .map_err(|err| err.to_string())?
        .map(|summary| summary.root)
        .unwrap_or_default();

    let root_label = root.to_string_lossy().into_owned();
    let outcome = mydisk_core::apply(
        Path::new(&root_label),
        &plan.items,
        false,
        mydisk_core::deleter_for(mode),
    );

    index
        .write_audit(
            "dupes.apply",
            &root_label,
            outcome.deleted_bytes,
            false,
            if outcome.skipped.is_empty() { "ok" } else { "partial" },
            &format!(
                "keep={keep:?}, {} files, {} skipped, mode={mode:?}",
                outcome.deleted_files,
                outcome.skipped.len()
            ),
        )
        .map_err(|err| err.to_string())?;

    println!(
        "{} · {} files · {} · {} skipped",
        match mode {
            mydisk_core::DeleteMode::Permanent => "permanently deleted",
            mydisk_core::DeleteMode::Trash => "moved to trash",
        },
        outcome.deleted_files,
        human(outcome.deleted_bytes),
        outcome.skipped.len()
    );

    Ok(())
}

fn human(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}
