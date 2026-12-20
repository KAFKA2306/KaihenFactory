use super::fs_guard::strip_win_verbatim;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnityEditorState {
    Closed,
    Open,
    StaleLockRemoved,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UnityProcessState {
    Running,
    NotRunning,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum RemovalOutcome {
    Removed,
    Held,
    Missing,
    Failed(String),
}

fn unity_lockfile_path(unity: &Path) -> PathBuf {
    unity.join("Temp").join("UnityLockfile")
}

fn normalize_project_path(value: &str) -> String {
    let mut text = value.trim().trim_matches('"').replace('/', "\\");
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        text = rest.to_owned();
    }
    while text.len() > 3 && text.ends_with('\\') {
        text.pop();
    }
    text.to_lowercase()
}

fn project_path_candidates(unity: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut push = |path: PathBuf| {
        let normalized = normalize_project_path(&path.to_string_lossy());
        if !normalized.is_empty() && !out.contains(&normalized) {
            out.push(normalized);
        }
    };
    if let Ok(canonical) = fs::canonicalize(unity) {
        push(strip_win_verbatim(&canonical));
    }
    if unity.is_absolute() {
        push(unity.to_path_buf());
    } else if let Ok(cwd) = std::env::current_dir() {
        push(cwd.join(unity));
    }
    out
}

fn split_windows_command_line(line: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut has_token = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                in_quotes = !in_quotes;
                has_token = true;
            }
            '\\' => {
                let mut count = 1usize;
                while matches!(chars.peek(), Some('\\')) {
                    chars.next();
                    count += 1;
                }
                if matches!(chars.peek(), Some('"')) {
                    for _ in 0..(count / 2) {
                        current.push('\\');
                    }
                    has_token = true;
                    chars.next();
                    if count % 2 == 1 {
                        current.push('"');
                    } else {
                        in_quotes = !in_quotes;
                    }
                } else {
                    for _ in 0..count {
                        current.push('\\');
                    }
                    has_token = true;
                }
            }
            c if c.is_whitespace() && !in_quotes => {
                if has_token {
                    args.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            c => {
                current.push(c);
                has_token = true;
            }
        }
    }
    if has_token {
        args.push(current);
    }
    args
}

fn command_line_targets_project(command_line: &str, targets: &[String]) -> bool {
    if targets.is_empty() {
        return false;
    }
    let args = split_windows_command_line(command_line);
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        if arg.eq_ignore_ascii_case("-projectPath") {
            if let Some(value) = args.get(index + 1) {
                if targets.contains(&normalize_project_path(value)) {
                    return true;
                }
            }
            index += 2;
            continue;
        }
        if let Some((key, value)) = arg.split_once('=') {
            if key.eq_ignore_ascii_case("-projectPath")
                && targets.contains(&normalize_project_path(value))
            {
                return true;
            }
        }
        if targets.contains(&normalize_project_path(arg)) {
            return true;
        }
        index += 1;
    }
    let haystack = command_line
        .replace('/', "\\")
        .to_lowercase()
        .replace(r"\\?\", "");
    for target in targets {
        if target.is_empty() {
            continue;
        }
        let mut from = 0usize;
        while let Some(offset) = haystack[from..].find(target) {
            let start = from + offset;
            let end = start + target.len();
            let before_ok = haystack[..start]
                .chars()
                .next_back()
                .map_or(true, |c| c.is_whitespace() || matches!(c, '"' | '\'' | '='));
            let after_ok = haystack[end..]
                .chars()
                .next()
                .map_or(true, |c| c.is_whitespace() || matches!(c, '"' | '\'' | '\\'));
            if before_ok && after_ok {
                return true;
            }
            from = start + target.len().max(1);
            while from < haystack.len() && !haystack.is_char_boundary(from) {
                from += 1;
            }
        }
    }
    false
}

#[cfg(windows)]
fn unity_process_state_for_project(unity: &Path) -> UnityProcessState {
    use std::process::Stdio;
    let probe = match super::setup::hidden_command("tasklist")
        .args(["/FI", "IMAGENAME eq Unity.exe", "/FO", "CSV", "/NH"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
    {
        Ok(out) if out.status.success() => out,
        _ => return UnityProcessState::Unknown,
    };
    let listed = String::from_utf8_lossy(&probe.stdout).to_lowercase();
    if !listed.contains("unity.exe") {
        return UnityProcessState::NotRunning;
    }
    let script = "[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false); \
                  Get-CimInstance Win32_Process -Filter \"Name='Unity.exe'\" | \
                  Select-Object ProcessId,CommandLine | ConvertTo-Json -Compress";
    let ps = match super::setup::hidden_command("powershell.exe")
        .args(["-NoProfile", "-Command", script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
    {
        Ok(out) if out.status.success() => out,
        _ => return UnityProcessState::Unknown,
    };
    let raw = String::from_utf8_lossy(&ps.stdout);
    let text = raw.trim().trim_start_matches('\u{feff}');
    if text.is_empty() {
        return UnityProcessState::Unknown;
    }
    let parsed: serde_json::Value = match serde_json::from_str(text) {
        Ok(value) => value,
        Err(_) => return UnityProcessState::Unknown,
    };
    let rows: Vec<&serde_json::Value> = match &parsed {
        serde_json::Value::Array(items) => items.iter().collect(),
        serde_json::Value::Object(_) => vec![&parsed],
        _ => return UnityProcessState::Unknown,
    };
    if rows.is_empty() {
        return UnityProcessState::Unknown;
    }
    let targets = project_path_candidates(unity);
    let mut unknown_command_line = false;
    for row in rows {
        let command_line = row
            .get("CommandLine")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        if command_line.trim().is_empty() {
            unknown_command_line = true;
            continue;
        }
        if command_line_targets_project(command_line, &targets) {
            return UnityProcessState::Running;
        }
    }
    if unknown_command_line {
        UnityProcessState::Unknown
    } else {
        UnityProcessState::NotRunning
    }
}

#[cfg(not(windows))]
fn unity_process_state_for_project(_unity: &Path) -> UnityProcessState {
    UnityProcessState::NotRunning
}

#[cfg(windows)]
fn remove_unity_lockfile_if_stale(
    unity: &Path,
    lock_path: &Path,
    probe: &dyn Fn(&Path) -> UnityProcessState,
) -> RemovalOutcome {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND,
        ERROR_LOCK_VIOLATION, ERROR_PATH_NOT_FOUND, ERROR_SHARING_VIOLATION,
        INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, DeleteFileW, DELETE, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_DELETE,
        OPEN_EXISTING,
    };

    let wide: Vec<u16> = lock_path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            DELETE,
            FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        let err = unsafe { GetLastError() };
        return match err {
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => RemovalOutcome::Missing,
            ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION | ERROR_ACCESS_DENIED => {
                RemovalOutcome::Held
            }
            _ => RemovalOutcome::Failed(format!("CreateFileW error {err}")),
        };
    }
    // While the delete-capable exclusive handle is open, re-check the process state so a
    // Unity Editor starting between the first probe and handle acquisition is never mistaken
    // for a stale lock. Unrelated processes cannot open the lockfile for read/write meanwhile.
    if probe(unity) != UnityProcessState::NotRunning {
        unsafe {
            CloseHandle(handle);
        }
        return RemovalOutcome::Held;
    }
    let ok = unsafe { DeleteFileW(wide.as_ptr()) };
    if ok == 0 {
        let err = unsafe { GetLastError() };
        unsafe {
            CloseHandle(handle);
        }
        return match err {
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => RemovalOutcome::Missing,
            ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION | ERROR_ACCESS_DENIED => {
                RemovalOutcome::Held
            }
            _ => RemovalOutcome::Failed(format!("DeleteFileW error {err}")),
        };
    }
    unsafe {
        CloseHandle(handle);
    }
    RemovalOutcome::Removed
}

#[cfg(not(windows))]
fn remove_unity_lockfile_if_stale(
    _unity: &Path,
    _lock_path: &Path,
    _probe: &dyn Fn(&Path) -> UnityProcessState,
) -> RemovalOutcome {
    // Without a Windows process/handle probe, keep the lockfile and fail closed.
    RemovalOutcome::Held
}

fn reconcile_with_probe(
    unity: &Path,
    probe: &dyn Fn(&Path) -> UnityProcessState,
) -> UnityEditorState {
    let lock_path = unity_lockfile_path(unity);
    let lock_exists = fs::symlink_metadata(&lock_path).is_ok();
    let process = probe(unity);
    if !lock_exists {
        return match process {
            UnityProcessState::Running | UnityProcessState::Unknown => UnityEditorState::Open,
            UnityProcessState::NotRunning => UnityEditorState::Closed,
        };
    }
    if process != UnityProcessState::NotRunning {
        return UnityEditorState::Open;
    }
    match remove_unity_lockfile_if_stale(unity, &lock_path, probe) {
        RemovalOutcome::Removed => {
            println!(
                "KAIHEN_PROGRESS: 残存した Temp/UnityLockfile を除去しました（対象プロジェクトのUnityプロセスなし）"
            );
            UnityEditorState::StaleLockRemoved
        }
        RemovalOutcome::Missing => {
            if probe(unity) == UnityProcessState::NotRunning {
                UnityEditorState::Closed
            } else {
                UnityEditorState::Open
            }
        }
        RemovalOutcome::Held => UnityEditorState::Open,
        RemovalOutcome::Failed(err) => {
            eprintln!("warning: 残存した Temp/UnityLockfile を除去できませんでした: {err}");
            UnityEditorState::Open
        }
    }
}

pub fn reconcile_unity_project_state(unity: &Path) -> UnityEditorState {
    reconcile_with_probe(unity, &unity_process_state_for_project)
}

pub fn unity_project_is_open(unity: &Path) -> bool {
    reconcile_unity_project_state(unity) == UnityEditorState::Open
}

pub fn ensure_unity_project_closed(unity: &Path) -> Result<(), String> {
    if unity_project_is_open(unity) {
        Err("Unity Editorが開いているため処理できません。Unity Editorを閉じてから再実行してください。".into())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write;

    fn probe_closed(_: &Path) -> UnityProcessState {
        UnityProcessState::NotRunning
    }

    fn probe_running(_: &Path) -> UnityProcessState {
        UnityProcessState::Running
    }

    fn probe_unknown(_: &Path) -> UnityProcessState {
        UnityProcessState::Unknown
    }

    fn workspace_with_lock() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let lock = tmp.path().join("Temp/UnityLockfile");
        fs::create_dir_all(lock.parent().unwrap()).unwrap();
        let mut file = File::create(&lock).unwrap();
        file.write_all(b"").unwrap();
        (tmp, lock)
    }

    #[test]
    fn command_line_matching_requires_exact_project_boundary() {
        let target = normalize_project_path(r"C:\ws\KaihenFactory\default");
        let targets = vec![target];
        assert!(command_line_targets_project(
            r#""C:\Unity\2022.3.22f1\Editor\Unity.exe" -projectPath "C:\ws\KaihenFactory\default" -batchmode"#,
            &targets
        ));
        assert!(command_line_targets_project(
            r"Unity.exe -projectPath=C:/WS/KaihenFactory/Default",
            &targets
        ));
        assert!(!command_line_targets_project(
            r#""C:\Unity\Editor\Unity.exe" -projectPath "C:\ws\KaihenFactory\default2""#,
            &targets
        ));
        assert!(!command_line_targets_project(
            r#""C:\Unity\Editor\Unity.exe" -projectPath "C:\ws\other""#,
            &targets
        ));
    }

    #[test]
    fn no_lock_without_unity_process_is_closed() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir_all(tmp.path().join("Temp")).unwrap();
        assert_eq!(
            reconcile_with_probe(tmp.path(), &probe_closed),
            UnityEditorState::Closed
        );
    }

    #[test]
    fn running_or_unknown_process_is_open_even_without_lockfile() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir_all(tmp.path().join("Temp")).unwrap();
        assert_eq!(
            reconcile_with_probe(tmp.path(), &probe_running),
            UnityEditorState::Open
        );
        assert_eq!(
            reconcile_with_probe(tmp.path(), &probe_unknown),
            UnityEditorState::Open
        );
    }

    #[test]
    fn stale_lock_only_is_removed_when_no_process_and_unheld() {
        let (tmp, lock) = workspace_with_lock();
        let state = reconcile_with_probe(tmp.path(), &probe_closed);
        #[cfg(windows)]
        {
            assert_eq!(state, UnityEditorState::StaleLockRemoved);
            assert!(!lock.exists());
        }
        #[cfg(not(windows))]
        {
            assert_eq!(state, UnityEditorState::Open);
            assert!(lock.exists());
        }
    }

    #[test]
    fn held_lockfile_is_preserved_even_without_unity_process() {
        let (tmp, lock) = workspace_with_lock();
        let _held = File::open(&lock).unwrap();
        let state = reconcile_with_probe(tmp.path(), &probe_closed);
        assert_eq!(state, UnityEditorState::Open);
        assert!(lock.exists(), "a held lockfile must never be deleted");
    }

    #[test]
    fn running_or_unknown_process_preserves_lockfile() {
        for probe in [probe_running as fn(&Path) -> UnityProcessState, probe_unknown] {
            let (tmp, lock) = workspace_with_lock();
            let state = reconcile_with_probe(tmp.path(), &probe);
            assert_eq!(state, UnityEditorState::Open);
            assert!(lock.exists(), "lockfile must be preserved while state is not proven stale");
        }
    }

    #[test]
    fn ensure_guard_recovers_stale_lock_and_blocks_active_editor() {
        let (tmp, lock) = workspace_with_lock();
        #[cfg(windows)]
        {
            assert!(ensure_unity_project_closed(tmp.path()).is_ok());
            assert!(!lock.exists());
        }
        #[cfg(not(windows))]
        {
            assert_eq!(
                ensure_unity_project_closed(tmp.path()).unwrap_err(),
                "Unity Editorが開いているため処理できません。Unity Editorを閉じてから再実行してください。"
            );
        }
        let _held = File::create(&lock).unwrap();
        assert_eq!(
            ensure_unity_project_closed(tmp.path()).unwrap_err(),
            "Unity Editorが開いているため処理できません。Unity Editorを閉じてから再実行してください。"
        );
    }
}
