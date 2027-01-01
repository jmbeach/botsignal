use crate::models::Session;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::SystemTime;
use sysinfo::{ProcessRefreshKind, RefreshKind, System, UpdateKind};

/// Resolve the current git branch for a given working directory.
/// Returns `None` if the directory is not a git repo or git is unavailable.
// @spec DISC-019, DISC-020
pub fn resolve_git_branch(cwd: &str) -> Option<String> {
    let output = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(cwd)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let branch = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if branch.is_empty() {
        None
    } else {
        Some(branch)
    }
}

#[derive(Debug, Clone)]
pub struct CandidateSession {
    pub session_id: String,
    pub transcript_path: String,
    pub last_modified: SystemTime,
}

#[derive(Debug, Clone)]
pub struct ProcessInfo {
    pub pid: u32,
    pub parent_pid: Option<u32>,
    pub cwd: String,
    pub start_time: SystemTime,
}

#[derive(Debug, Clone)]
pub struct DedupResult {
    pub pid: u32,
    pub session_id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SessionFileEntry {
    pub project_path: String,
    pub transcript_path: String,
    pub session_id: String,
}

/// Detect the terminal emulator from environment variables.
/// Checks terminal-specific env vars first, then TERM_PROGRAM.
/// Returns the canonical app name if found, or None.
// @spec DISC-021, DISC-022, DISC-023
pub fn detect_terminal_from_env() -> Option<String> {
    // Terminal-specific env vars (highest priority)
    if std::env::var("GHOSTTY_RESOURCES_DIR").is_ok() {
        return Some("Ghostty".to_string());
    }
    if std::env::var("ALACRITTY_LOG").is_ok() || std::env::var("ALACRITTY_SOCKET").is_ok() {
        return Some("Alacritty".to_string());
    }
    if std::env::var("KITTY_PID").is_ok() || std::env::var("KITTY_WINDOW_ID").is_ok() {
        return Some("kitty".to_string());
    }
    if std::env::var("WEZTERM_EXECUTABLE").is_ok() || std::env::var("WEZTERM_PANE").is_ok() {
        return Some("WezTerm".to_string());
    }

    // TERM_PROGRAM fallback
    if let Ok(term_program) = std::env::var("TERM_PROGRAM") {
        return match term_program.as_str() {
            "iTerm.app" => Some("iTerm2".to_string()),
            "WarpTerminal" => Some("Warp".to_string()),
            "Hyper" => Some("Hyper".to_string()),
            "Apple_Terminal" => Some("Terminal".to_string()),
            "ghostty" => Some("Ghostty".to_string()),
            "Alacritty" => Some("Alacritty".to_string()),
            _ => None,
        };
    }

    None
}

/// Walk the current process's ancestor chain to find a known terminal emulator.
/// Returns the canonical app name (for `open -a`) if found, or None.
/// Checks environment variables first, then falls back to process-tree walking.
// @spec DISC-024, DISC-025
pub fn detect_terminal_app() -> Option<String> {
    detect_terminal_from_env().or_else(|| {
        const KNOWN_TERMINALS: &[(&str, &str)] = &[
            ("ghostty", "Ghostty"),
            ("iterm2", "iTerm2"),
            ("terminal", "Terminal"),
            ("alacritty", "Alacritty"),
            ("kitty", "kitty"),
            ("wezterm-gui", "WezTerm"),
            ("wezterm", "WezTerm"),
            ("hyper", "Hyper"),
            ("warp", "Warp"),
        ];

        let sys = System::new_with_specifics(
            RefreshKind::nothing().with_processes(ProcessRefreshKind::nothing()),
        );

        let mut pid = sysinfo::get_current_pid().ok()?;

        for _ in 0..20 {
            let process = sys.process(pid)?;
            let name = process.name().to_string_lossy().to_lowercase();

            for (pattern, app_name) in KNOWN_TERMINALS {
                if name == *pattern {
                    return Some(app_name.to_string());
                }
            }

            pid = process.parent()?;
        }

        None
    })
}

/// Check whether a sysinfo Process represents a Claude CLI instance.
/// Checks the executable filename first (positive match only), then falls back
/// to the kernel process name. The fallback is necessary because native installs
/// run a versioned binary (e.g. `.../versions/2.1.92`), so exe filename != "claude"
/// but the kernel process name is still "claude".
fn is_claude_process(p: &sysinfo::Process) -> bool {
    if let Some(file_name) = p
        .exe()
        .and_then(|ep| ep.file_name().map(|f| f.to_os_string()))
        && file_name.to_string_lossy() == "claude"
    {
        return true;
    }
    p.name().to_string_lossy() == "claude"
}

pub fn enumerate_claude_processes() -> Option<Vec<ProcessInfo>> {
    let sys = System::new_with_specifics(
        RefreshKind::nothing().with_processes(
            ProcessRefreshKind::nothing()
                .with_cwd(UpdateKind::Always)
                .with_exe(UpdateKind::Always),
        ),
    );
    claude_processes_in(&sys)
}

/// The Claude processes in a listing of the process table, or `None` if the
/// listing failed. sysinfo reports no error, but a listing that worked always
/// includes the current process.
// @spec DISC-001, DISC-002, DISC-003, DISC-030, DISC-031, DISC-032, REAP-015
pub fn claude_processes_in(sys: &System) -> Option<Vec<ProcessInfo>> {
    if sys
        .process(sysinfo::Pid::from_u32(std::process::id()))
        .is_none()
    {
        tracing::debug!("the process table could not be read");
        return None;
    }

    let processes: Vec<ProcessInfo> = sys
        .processes()
        .values()
        .filter(|p| is_claude_process(p))
        .filter_map(|p| {
            let pid = p.pid().as_u32();
            let parent_pid = p.parent().map(|ppid| ppid.as_u32());
            let cwd = p.cwd()?.to_string_lossy().to_string();
            let start_time =
                SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(p.start_time());
            Some(ProcessInfo {
                pid,
                parent_pid,
                cwd,
                start_time,
            })
        })
        .collect();

    // Drop child claude processes (e.g. Bun spawns a subprocess of itself).
    // Only keep root processes whose parent is not also a claude process.
    let claude_pids: HashSet<u32> = processes.iter().map(|p| p.pid).collect();
    let processes: Vec<ProcessInfo> = processes
        .into_iter()
        .filter(|p| !p.parent_pid.is_some_and(|ppid| claude_pids.contains(&ppid)))
        .collect();

    if processes.is_empty() {
        tracing::debug!("enumerate_claude_processes: no claude processes found");
    } else {
        tracing::debug!(
            count = processes.len(),
            "enumerate_claude_processes: found claude processes"
        );
        for p in &processes {
            tracing::debug!(pid = p.pid, cwd = %p.cwd, "claude process");
        }
    }

    Some(processes)
}

/// Find the Claude process the current process runs under: the nearest Claude
/// ancestor within 20 levels, then up through any parents that are also Claude,
/// so the result is the process enumeration keeps (DISC-003).
// @spec DISC-026, DISC-027
pub fn find_claude_ancestor() -> Option<u32> {
    const SEARCH_DEPTH: usize = 20;
    let sys = System::new_with_specifics(
        RefreshKind::nothing()
            .with_processes(ProcessRefreshKind::nothing().with_exe(UpdateKind::Always)),
    );
    let mut pid = sysinfo::get_current_pid().ok()?;
    let mut found = None;
    for _ in 0..SEARCH_DEPTH {
        pid = sys.process(pid)?.parent()?;
        let ancestor = sys.process(pid)?;
        if is_claude_process(ancestor) {
            found = Some(ancestor);
            break;
        }
    }
    let mut claude = found?;
    while let Some(parent) = claude.parent().and_then(|ppid| sys.process(ppid)) {
        if !is_claude_process(parent) {
            break;
        }
        claude = parent;
    }
    Some(claude.pid().as_u32())
}

/// The first listing from `list` that succeeds, or `None` after three failures.
/// Startup discovers only once, so one unlucky listing must not decide it.
// @spec DISC-033
pub fn list_for_startup(
    mut list: impl FnMut() -> Option<Vec<ProcessInfo>>,
) -> Option<Vec<ProcessInfo>> {
    const RETRIES: usize = 2;
    const RETRY_DELAY: std::time::Duration = std::time::Duration::from_millis(100);

    let mut listing = list();
    for _ in 0..RETRIES {
        if listing.is_some() {
            break;
        }
        std::thread::sleep(RETRY_DELAY);
        listing = list();
    }
    listing
}

// @spec DISC-011, DISC-033, DISC-034
pub fn discover_sessions() -> Vec<Session> {
    let Some(claude_processes) = list_for_startup(enumerate_claude_processes) else {
        // stderr rather than `tracing`, so RUST_LOG cannot hide it.
        eprintln!(
            "Warning: the process table could not be read, so sessions already running will not be \
             listed until their SessionStart hook fires again."
        );
        return Vec::new();
    };
    let pane_pid_map = crate::tmux::build_pane_pid_map();
    discover_sessions_with_processes(claude_processes, &pane_pid_map)
}

// @spec DISC-012, DISC-013, DISC-014, DISC-015, DISC-016, DISC-017, DISC-018, DISC-028, DISC-029, REG-025, REG-026, SESS-001, SESS-011
pub fn discover_sessions_with_processes(
    claude_processes: Vec<ProcessInfo>,
    pane_pid_map: &HashMap<u32, String>,
) -> Vec<Session> {
    if claude_processes.is_empty() {
        return Vec::new();
    }

    let home = match std::env::var("HOME") {
        Ok(h) => h,
        Err(_) => return Vec::new(),
    };
    let projects_dir = Path::new(&home).join(".claude").join("projects");
    if !projects_dir.exists() {
        return Vec::new();
    }

    let session_entries = enumerate_session_files(&projects_dir);

    let project_paths: Vec<String> = session_entries
        .iter()
        .map(|e| e.project_path.clone())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();

    // Collect dir names for encoded path fallback
    let dir_names: Vec<String> = match fs::read_dir(&projects_dir) {
        Ok(entries) => entries
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().map(|ft| ft.is_dir()).unwrap_or(false))
            .filter_map(|e| e.file_name().into_string().ok())
            .collect(),
        Err(_) => Vec::new(),
    };

    let mut candidate_sessions_per_process: Vec<Vec<CandidateSession>> = Vec::new();

    for proc in &claude_processes {
        let mut candidates = Vec::new();

        // Direct path matching
        let matched_projects = match_process_to_sessions(&proc.cwd, &project_paths);

        if matched_projects.is_empty() {
            // Encoded path fallback
            for dir_name in &dir_names {
                if match_encoded_path(&proc.cwd, dir_name) {
                    let entries_for_dir: Vec<&SessionFileEntry> = session_entries
                        .iter()
                        .filter(|e| {
                            let dir_path = projects_dir.join(dir_name);
                            e.transcript_path
                                .starts_with(dir_path.to_string_lossy().as_ref())
                        })
                        .collect();

                    for entry in entries_for_dir {
                        if let Ok(meta) = fs::metadata(&entry.transcript_path)
                            && let Ok(modified) = meta.modified()
                        {
                            candidates.push(CandidateSession {
                                session_id: entry.session_id.clone(),
                                transcript_path: entry.transcript_path.clone(),
                                last_modified: modified,
                            });
                        }
                    }
                }
            }
        } else {
            for project_path in &matched_projects {
                let entries_for_project: Vec<&SessionFileEntry> = session_entries
                    .iter()
                    .filter(|e| &e.project_path == project_path)
                    .collect();

                for entry in entries_for_project {
                    if let Ok(meta) = fs::metadata(&entry.transcript_path)
                        && let Ok(modified) = meta.modified()
                    {
                        candidates.push(CandidateSession {
                            session_id: entry.session_id.clone(),
                            transcript_path: entry.transcript_path.clone(),
                            last_modified: modified,
                        });
                    }
                }
            }
        }

        let filtered = filter_sessions_by_time(&candidates, proc.start_time, 5);
        candidate_sessions_per_process.push(filtered);
    }

    let dedup_results = deduplicate_sessions(&claude_processes, &candidate_sessions_per_process);

    // A process is sure of its session only when no other process could claim
    // any of its candidate transcripts; otherwise the recency match may be wrong.
    let mut claimants: HashMap<&str, usize> = HashMap::new();
    for candidates in &candidate_sessions_per_process {
        let ids: HashSet<&str> = candidates.iter().map(|c| c.session_id.as_str()).collect();
        for id in ids {
            *claimants.entry(id).or_default() += 1;
        }
    }
    let unambiguous_pids: HashSet<u32> = claude_processes
        .iter()
        .zip(&candidate_sessions_per_process)
        .filter(|(_, candidates)| {
            candidates
                .iter()
                .all(|c| claimants[c.session_id.as_str()] == 1)
        })
        .map(|(proc, _)| proc.pid)
        .collect();

    dedup_results
        .into_iter()
        .filter_map(|r| {
            let session_id = r.session_id?;
            let proc = claude_processes.iter().find(|p| p.pid == r.pid)?;

            // Find transcript path from candidates
            let transcript_path = candidate_sessions_per_process
                .iter()
                .flatten()
                .find(|c| c.session_id == session_id)
                .map(|c| c.transcript_path.clone());

            let tmux_pane = proc
                .parent_pid
                .and_then(|ppid| pane_pid_map.get(&ppid).cloned());

            let terminal_app = if tmux_pane.is_some() {
                Some("tmux".to_string())
            } else {
                detect_terminal_from_env()
            };

            // Permission mode comes from the pane reading taken when the
            // session is registered (state_poller::register_discovered).
            let permission_mode = None;

            let current_state = transcript_path
                .as_deref()
                .map(infer_session_state)
                .or_else(|| Some("active".to_string()));

            let last_updated = transcript_path.as_deref().and_then(|p| {
                let meta = fs::metadata(p).ok()?;
                let mtime = meta.modified().ok()?;
                let dt: chrono::DateTime<chrono::Utc> = mtime.into();
                Some(dt.to_rfc3339())
            });

            let branch = resolve_git_branch(&proc.cwd);
            let (tmux_session_name, tmux_window_name) = tmux_pane
                .as_deref()
                .and_then(crate::tmux::resolve_tmux_context)
                .map(|ctx| (Some(ctx.session_name), Some(ctx.window_name)))
                .unwrap_or((None, None));

            let last_state_change_message_uuid = transcript_path
                .as_deref()
                .and_then(|path| read_last_message_uuid(path).ok().flatten());

            Some(Session {
                session_id,
                cwd: Some(proc.cwd.clone()),
                pid: unambiguous_pids.contains(&proc.pid).then_some(proc.pid),
                transcript_path,
                tmux_pane,
                permission_mode,
                terminal_app,
                current_state,
                last_lines: None,
                last_updated,
                branch,
                tmux_session_name,
                tmux_window_name,
                pinned: false,
                last_state_change_message_uuid,
                prev_state_change_message_uuid: None,
            })
        })
        .collect()
}

// @spec DISC-004, DISC-005
pub fn enumerate_session_files(base_path: &Path) -> Vec<SessionFileEntry> {
    let mut results = Vec::new();

    let entries = match fs::read_dir(base_path) {
        Ok(e) => e,
        Err(_) => return results,
    };

    for entry in entries.flatten() {
        if !entry.file_type().map(|ft| ft.is_dir()).unwrap_or(false) {
            continue;
        }

        let project_dir = entry.path();

        // Try to read sessions-index.json for project_path
        let index_path = project_dir.join("sessions-index.json");
        let project_path = if let Ok(content) = fs::read_to_string(&index_path) {
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&content) {
                json.get("project_path")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
            } else {
                None
            }
        } else {
            None
        };

        let project_path =
            project_path.unwrap_or_else(|| entry.file_name().to_string_lossy().to_string());

        // List all .jsonl files
        if let Ok(files) = fs::read_dir(&project_dir) {
            for file in files.flatten() {
                let file_name = file.file_name().to_string_lossy().to_string();
                if file_name.ends_with(".jsonl") {
                    let session_id = file_name.trim_end_matches(".jsonl").to_string();
                    results.push(SessionFileEntry {
                        project_path: project_path.clone(),
                        transcript_path: file.path().to_string_lossy().to_string(),
                        session_id,
                    });
                }
            }
        }
    }

    results
}

// @spec DISC-006
pub fn match_process_to_sessions(process_cwd: &str, projects: &[String]) -> Vec<String> {
    projects
        .iter()
        .filter(|project_path| {
            if process_cwd == project_path.as_str() {
                return true;
            }
            // Check if process_cwd is a subdirectory (must have path separator after project_path)
            if process_cwd.starts_with(project_path.as_str()) {
                let rest = &process_cwd[project_path.len()..];
                return rest.starts_with('/');
            }
            false
        })
        .cloned()
        .collect()
}

pub fn encode_path(path: &str) -> String {
    path.replace(['/', '_'], "-")
}

// @spec DISC-007
pub fn match_encoded_path(cwd: &str, dir_name: &str) -> bool {
    encode_path(cwd) == dir_name
}

// @spec DISC-008
pub fn filter_sessions_by_time(
    sessions: &[CandidateSession],
    process_start: SystemTime,
    buffer_secs: u64,
) -> Vec<CandidateSession> {
    let cutoff = process_start - std::time::Duration::from_secs(buffer_secs);
    sessions
        .iter()
        .filter(|s| s.last_modified > cutoff)
        .cloned()
        .collect()
}

// @spec DISC-009, DISC-010
pub fn deduplicate_sessions(
    processes: &[ProcessInfo],
    candidate_sessions: &[Vec<CandidateSession>],
) -> Vec<DedupResult> {
    // Pair each process with its index (to access candidate_sessions)
    let mut indexed: Vec<(usize, &ProcessInfo)> = processes.iter().enumerate().collect();

    // Sort newest-first by start_time
    indexed.sort_by_key(|(_, process)| Reverse(process.start_time));

    let mut claimed: HashSet<String> = HashSet::new();
    let mut results: Vec<DedupResult> = Vec::with_capacity(processes.len());

    for (idx, proc) in &indexed {
        let candidates = &candidate_sessions[*idx];

        // Find first unclaimed candidate (sorted by last_modified descending for newest-first)
        let mut sorted_candidates: Vec<&CandidateSession> = candidates.iter().collect();
        sorted_candidates.sort_by_key(|candidate| Reverse(candidate.last_modified));

        let matched = sorted_candidates
            .iter()
            .find(|c| !claimed.contains(&c.session_id))
            .map(|c| c.session_id.clone());

        if let Some(ref sid) = matched {
            claimed.insert(sid.clone());
        }

        results.push(DedupResult {
            pid: proc.pid,
            session_id: matched,
        });
    }

    results
}

/// How much of a transcript the preview and uuid readers read at a time.
const TRANSCRIPT_BLOCK: u64 = 128 * 1024;

/// How many messages a session's `last_lines` holds.
const PREVIEW_MESSAGES: usize = 5;

/// Passes the lines in the first `len` bytes of `source` to `visit`, newest
/// first, until `visit` breaks or the start is reached.
///
/// Reads backward one block at a time. A line cut by a block's edge is kept in
/// pieces and visited once the block holding its beginning has been read. A
/// failed or short read ends the scan, drops the incomplete line, and is returned.
// @spec TRANS-013, TRANS-014, TRANS-017, TRANS-018, TRANS-019, TRANS-020
fn visit_lines_from_end<R: Read + Seek>(
    mut source: R,
    len: u64,
    mut visit: impl FnMut(&[u8]) -> ControlFlow<()>,
) -> io::Result<()> {
    let mut block = Vec::new();
    // The incomplete line, last piece first.
    let mut pieces: Vec<Vec<u8>> = Vec::new();
    let mut end = len;

    while end > 0 {
        let start = end.saturating_sub(TRANSCRIPT_BLOCK);
        block.resize((end - start) as usize, 0);
        source.seek(SeekFrom::Start(start))?;
        source.read_exact(&mut block)?;

        let mut rest = block.as_slice();
        while let Some(newline) = rest.iter().rposition(|&byte| byte == b'\n') {
            let line = &rest[newline + 1..];
            let flow = if pieces.is_empty() {
                visit(line)
            } else {
                visit(&join_pieces(line, &mut pieces))
            };
            if flow.is_break() {
                return Ok(());
            }
            rest = &rest[..newline];
        }
        pieces.push(rest.to_vec());
        end = start;
    }

    // The file's first line has no newline before it.
    let _ = visit(&join_pieces(&[], &mut pieces));
    Ok(())
}

/// Joins a line's beginning to its later pieces, and empties `pieces`.
fn join_pieces(beginning: &[u8], pieces: &mut Vec<Vec<u8>>) -> Vec<u8> {
    let mut line = beginning.to_vec();
    for piece in pieces.drain(..).rev() {
        line.extend(piece);
    }
    line
}

/// Writes a failed transcript read to stderr, once per path: the preview is read
/// for every session on every `GET /status`. Names both effects whichever read
/// failed, because no second line follows for the other.
// @spec TRANS-022, TRANS-023
pub(crate) fn report_failed_read(path: &Path, error: &io::Error) {
    static REPORTED: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Default::default);

    let mut reported = REPORTED.lock().unwrap_or_else(PoisonError::into_inner);
    if reported.insert(path.to_path_buf()) {
        // stderr rather than `tracing`, so RUST_LOG cannot hide it.
        eprintln!(
            "Error: could not read the transcript {}: {error}. The session's message preview and \
             activity window may be incomplete or empty. Check that this path is a readable \
             transcript file; if it is, this is probably a gap in botsignal's transcript \
             reading. Further failures on this file are not reported.",
            path.display()
        );
    }
}

/// Opens a transcript, reporting a failure unless the file does not exist: a new
/// session's transcript may not have been written yet.
// @spec TRANS-022, TRANS-024
pub(crate) fn open_transcript(path: &Path) -> Option<File> {
    File::open(path)
        .inspect_err(|error| {
            if error.kind() != io::ErrorKind::NotFound {
                report_failed_read(path, error);
            }
        })
        .ok()
}

/// Opens a transcript to be read from its end, and takes its length.
fn open_with_length(path: &Path) -> Option<(File, u64)> {
    let file = open_transcript(path)?;
    let metadata = file
        .metadata()
        .inspect_err(|error| report_failed_read(path, error))
        .ok()?;
    Some((file, metadata.len()))
}

/// A transcript read that says nothing about what the file holds, because the
/// file is missing, cannot be opened, or failed while being read. Any failure
/// worth reporting has been reported already.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadNotCompleted;

/// Returns the uuid of the newest transcript entry that has one, or `Ok(None)`
/// if the file was read to its start and holds no such entry. Returns
/// `Err(ReadNotCompleted)` if the file is missing, cannot be opened, or fails
/// while being read; a caller that holds an earlier uuid should keep it.
// @spec TRANS-006, TRANS-007, TRANS-008, TRANS-025
pub fn read_last_message_uuid(transcript_path: &str) -> Result<Option<String>, ReadNotCompleted> {
    let path = Path::new(transcript_path);
    let (file, len) = open_with_length(path).ok_or(ReadNotCompleted)?;
    newest_uuid(file, len).map_err(|error| {
        report_failed_read(path, &error);
        ReadNotCompleted
    })
}

/// Finds the newest uuid in the first `len` bytes of an open transcript.
/// Takes any seekable source so that tests can watch its reads and make them fail.
pub fn newest_uuid<R: Read + Seek>(source: R, len: u64) -> io::Result<Option<String>> {
    let mut newest = None;
    visit_lines_from_end(source, len, |line| {
        // Lines with invalid UTF-8 fail to parse here. The activity window
        // skips them too, so it could not find an anchor that named one.
        if let Ok(entry) = serde_json::from_slice::<serde_json::Value>(line)
            && let Some(uuid) = entry.get("uuid").and_then(|u| u.as_str())
        {
            newest = Some(uuid.to_string());
            return ControlFlow::Break(());
        }
        ControlFlow::Continue(())
    })?;
    Ok(newest)
}

/// Returns the last 5 messages of a transcript, oldest first, for a session's
/// `last_lines`. Returns an empty list if the file holds no messages, and `None`
/// if it cannot be opened or a read fails before any message is found.
// @spec TRANS-001, TRANS-002, TRANS-003, TRANS-004, TRANS-005, TRANS-016, TRANS-021
pub fn read_last_lines(path: &Path) -> Option<Vec<serde_json::Value>> {
    let (file, len) = open_with_length(path)?;
    let (messages, outcome) = newest_messages(file, len);
    if let Err(error) = outcome {
        report_failed_read(path, &error);
    }
    messages
}

/// Finds the preview's messages in the first `len` bytes of an open transcript,
/// and says whether a read failed. The messages are `None` if one failed before
/// any was found.
/// Takes any seekable source so that tests can watch its reads and make them fail.
pub fn newest_messages<R: Read + Seek>(
    source: R,
    len: u64,
) -> (Option<Vec<serde_json::Value>>, io::Result<()>) {
    let mut messages = Vec::with_capacity(PREVIEW_MESSAGES);
    let outcome = visit_lines_from_end(source, len, |line| {
        // Invalid UTF-8 is repaired, so a damaged message is still shown.
        if let Ok(entry) = serde_json::from_str(&String::from_utf8_lossy(line))
            && is_message(&entry)
        {
            messages.push(entry);
            if messages.len() == PREVIEW_MESSAGES {
                return ControlFlow::Break(());
            }
        }
        ControlFlow::Continue(())
    });
    messages.reverse();
    let nothing_known = outcome.is_err() && messages.is_empty();
    ((!nothing_known).then_some(messages), outcome)
}

/// Whether a transcript entry holds something the user or the agent said.
// @spec TRANS-015
fn is_message(entry: &serde_json::Value) -> bool {
    let is_text = |text: &serde_json::Value| text.as_str().is_some_and(|t| !t.trim().is_empty());

    if !matches!(entry["type"].as_str(), Some("user" | "assistant")) || entry["isMeta"] == true {
        return false;
    }
    match &entry["message"]["content"] {
        serde_json::Value::Array(blocks) => blocks
            .iter()
            .any(|block| block["type"] == "text" && is_text(&block["text"])),
        content => is_text(content),
    }
}

/// Read a JSONL transcript file and infer the current session state from its
/// last valid entry.
///
/// Returns one of: "idle", "active", "waiting_for_permission", "waiting_for_user".
/// Defaults to "active" for missing, empty, or malformed files.
///
/// Reads only the tail of the file (up to 128 KB) to avoid loading large
/// transcripts entirely into memory.
// @spec SESS-004, SESS-012, SESS-013, SESS-014, SESS-015, SESS-016, SESS-017, TRANS-012
pub fn infer_session_state(path: &str) -> String {
    let mut file = match fs::File::open(path) {
        Ok(f) => f,
        Err(_) => return "active".to_string(),
    };

    let file_len = match file.metadata() {
        Ok(m) => m.len(),
        Err(_) => return "active".to_string(),
    };

    const TAIL_SIZE: u64 = 128 * 1024;
    let start = file_len.saturating_sub(TAIL_SIZE);
    if start > 0 && file.seek(SeekFrom::Start(start)).is_err() {
        return "active".to_string();
    }

    let mut content = String::new();
    if file.read_to_string(&mut content).is_err() {
        return "active".to_string();
    }

    // Find the last non-empty line that parses as valid JSON
    for line in content.lines().rev() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let value: serde_json::Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(_) => continue,
        };

        let entry_type = value.get("type").and_then(|t| t.as_str()).unwrap_or("");

        match entry_type {
            "user" => {
                // Skip meta entries (system-generated wrappers)
                if value
                    .get("isMeta")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false)
                {
                    continue;
                }
                // Skip local command entries (/exit, stdout, caveats)
                if value
                    .get("message")
                    .and_then(|m| m.get("content"))
                    .and_then(|c| c.as_str())
                    .is_some_and(|content| {
                        content.contains("<command-name>")
                            || content.contains("<local-command-stdout>")
                            || content.contains("<local-command-caveat>")
                    })
                {
                    continue;
                }
                // Check if the user message is an interrupt marker
                let content = value.get("message").and_then(|m| m.get("content"));
                if let Some(c) = content {
                    if let Some(s) = c.as_str() {
                        if s == "[Request interrupted by user]" {
                            return "idle".to_string();
                        }
                    } else if let Some(arr) = c.as_array() {
                        for item in arr {
                            if item.get("type").and_then(|t| t.as_str()) == Some("text")
                                && let Some(text) = item.get("text").and_then(|t| t.as_str())
                                && text == "[Request interrupted by user]"
                            {
                                return "idle".to_string();
                            }
                        }
                    }
                }
                return "active".to_string();
            }
            "assistant" => {
                let message = match value.get("message") {
                    Some(m) => m,
                    None => return "active".to_string(),
                };
                let stop_reason = message.get("stop_reason").and_then(|s| s.as_str());

                match stop_reason {
                    Some("end_turn") | Some("stop_sequence") => return "idle".to_string(),
                    Some("tool_use") => {
                        // Check content array for tool_use entries
                        if let Some(content_arr) = message.get("content").and_then(|c| c.as_array())
                        {
                            let has_ask_user = content_arr.iter().any(|item| {
                                item.get("type").and_then(|t| t.as_str()) == Some("tool_use")
                                    && item.get("name").and_then(|n| n.as_str())
                                        == Some("AskUserQuestion")
                            });
                            if has_ask_user {
                                return "waiting_for_user".to_string();
                            }
                            return "waiting_for_permission".to_string();
                        }
                        return "waiting_for_permission".to_string();
                    }
                    // Skip assistant messages with no stop_reason (streaming/partial)
                    None => continue,
                    _ => return "active".to_string(),
                }
            }
            // Skip non-meaningful entries: system, progress, file-history-snapshot, etc.
            _ => continue,
        }
    }

    "active".to_string()
}
