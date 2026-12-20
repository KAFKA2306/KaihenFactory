"""Detect real Unity Editor usage and safely recover stale Temp/UnityLockfile."""
import ctypes
import json
import os
from pathlib import Path
import subprocess
import sys

# Keep the internal process probe independent from caller subprocess monkeypatches.
_POPEN = subprocess.Popen
MESSAGE = "Unity Editorが開いているため処理できません。Unity Editorを閉じてから再実行してください。"

if os.name == "nt":
    from ctypes import wintypes

    _KERNEL32 = ctypes.WinDLL("kernel32", use_last_error=True)
    _KERNEL32.CreateFileW.restype = wintypes.HANDLE
    _KERNEL32.CreateFileW.argtypes = [
        wintypes.LPCWSTR,
        wintypes.DWORD,
        wintypes.DWORD,
        wintypes.LPVOID,
        wintypes.DWORD,
        wintypes.DWORD,
        wintypes.HANDLE,
    ]
    _KERNEL32.DeleteFileW.restype = wintypes.BOOL
    _KERNEL32.DeleteFileW.argtypes = [wintypes.LPCWSTR]
    _KERNEL32.CloseHandle.restype = wintypes.BOOL
    _KERNEL32.CloseHandle.argtypes = [wintypes.HANDLE]
    _INVALID_HANDLE_VALUE = wintypes.HANDLE(-1).value
    _DELETE = 0x00010000
    _FILE_SHARE_DELETE = 0x00000004
    _OPEN_EXISTING = 3
    _FILE_ATTRIBUTE_NORMAL = 0x00000080


def _normalize_project_path(value):
    text = str(value).strip().strip('"').replace("/", "\\")
    if text.startswith("\\\\?\\"):
        text = text[4:]
    while len(text) > 3 and text.endswith("\\"):
        text = text[:-1]
    return text.lower()


def _project_paths(unity):
    unity = Path(unity)
    candidates = []

    def add(path):
        normalized = _normalize_project_path(path)
        if normalized and normalized not in candidates:
            candidates.append(normalized)

    try:
        add(unity.resolve())
    except OSError:
        pass
    add(Path(os.path.abspath(str(unity))))
    return candidates


def _split_windows_command_line(line):
    args = []
    current = []
    in_quotes = False
    has_token = False
    index = 0
    length = len(line)
    while index < length:
        ch = line[index]
        if ch == '"':
            in_quotes = not in_quotes
            has_token = True
            index += 1
        elif ch == "\\":
            end = index
            while end < length and line[end] == "\\":
                end += 1
            count = end - index
            if end < length and line[end] == '"':
                current.extend("\\" * (count // 2))
                has_token = True
                if count % 2 == 1:
                    current.append('"')
                else:
                    in_quotes = not in_quotes
                index = end + 1
            else:
                current.extend("\\" * count)
                has_token = True
                index = end
        elif ch.isspace() and not in_quotes:
            if has_token:
                args.append("".join(current))
                current = []
                has_token = False
            index += 1
        else:
            current.append(ch)
            has_token = True
            index += 1
    if has_token:
        args.append("".join(current))
    return args


def _command_line_targets_project(command_line, targets):
    if not targets:
        return False
    args = _split_windows_command_line(command_line)
    index = 0
    while index < len(args):
        arg = args[index]
        if arg.lower() == "-projectpath":
            if index + 1 < len(args) and _normalize_project_path(args[index + 1]) in targets:
                return True
            index += 2
            continue
        if "=" in arg:
            key, _, value = arg.partition("=")
            if key.lower() == "-projectpath" and _normalize_project_path(value) in targets:
                return True
        if _normalize_project_path(arg) in targets:
            return True
        index += 1
    haystack = command_line.replace("/", "\\").lower().replace("\\\\?\\", "")
    for target in targets:
        if not target:
            continue
        from_index = 0
        while True:
            position = haystack.find(target, from_index)
            if position < 0:
                break
            end = position + len(target)
            before = haystack[position - 1] if position > 0 else ""
            after = haystack[end] if end < len(haystack) else ""
            before_ok = not before or before.isspace() or before in "\"'="
            after_ok = not after or after.isspace() or after in "\"'\\"
            if before_ok and after_ok:
                return True
            from_index = position + max(1, len(target))
    return False


def _run_hidden(args, timeout=5):
    kwargs = {
        "stdin": subprocess.DEVNULL,
        "stdout": subprocess.PIPE,
        "stderr": subprocess.DEVNULL,
        "text": True,
        "encoding": "utf-8",
        "errors": "replace",
    }
    create_no_window = getattr(subprocess, "CREATE_NO_WINDOW", 0)
    if create_no_window:
        kwargs["creationflags"] = create_no_window
    proc = _POPEN(args, **kwargs)
    try:
        stdout, _ = proc.communicate(timeout=timeout)
    except subprocess.TimeoutExpired:
        proc.kill()
        proc.communicate()
        raise
    return proc.returncode, stdout or ""


def _windows_unity_process_state(unity):
    """Return running / not_running / unknown for Unity.exe processes on this project."""
    try:
        returncode, stdout = _run_hidden(
            ["tasklist", "/FI", "IMAGENAME eq Unity.exe", "/FO", "CSV", "/NH"], timeout=5
        )
    except (OSError, subprocess.SubprocessError):
        return "unknown"
    if returncode != 0:
        return "unknown"
    if "unity.exe" not in stdout.lower():
        return "not_running"
    script = (
        "[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false); "
        "Get-CimInstance Win32_Process -Filter \"Name='Unity.exe'\" | "
        "Select-Object ProcessId,CommandLine | ConvertTo-Json -Compress"
    )
    try:
        returncode, stdout = _run_hidden(
            ["powershell.exe", "-NoProfile", "-Command", script], timeout=8
        )
    except (OSError, subprocess.SubprocessError):
        return "unknown"
    if returncode != 0:
        return "unknown"
    raw = (stdout or "").lstrip("\ufeff").strip()
    if not raw:
        return "unknown"
    try:
        parsed = json.loads(raw)
    except ValueError:
        return "unknown"
    if isinstance(parsed, dict):
        rows = [parsed]
    elif isinstance(parsed, list):
        rows = parsed
    else:
        return "unknown"
    if not rows:
        return "unknown"
    targets = _project_paths(unity)
    unknown_command_line = False
    for row in rows:
        if not isinstance(row, dict):
            return "unknown"
        command_line = row.get("CommandLine")
        if not isinstance(command_line, str) or not command_line.strip():
            unknown_command_line = True
            continue
        if _command_line_targets_project(command_line, targets):
            return "running"
    return "unknown" if unknown_command_line else "not_running"


def _remove_stale_lock_windows(unity, lock_path, probe):
    handle = _KERNEL32.CreateFileW(
        str(lock_path),
        _DELETE,
        _FILE_SHARE_DELETE,
        None,
        _OPEN_EXISTING,
        _FILE_ATTRIBUTE_NORMAL,
        None,
    )
    if handle == _INVALID_HANDLE_VALUE:
        err = ctypes.get_last_error()
        if err in (2, 3):
            return "missing"
        if err in (5, 32, 33):
            return "held"
        return f"failed:{err}"
    try:
        # Holding a delete-capable handle blocks a new Unity Editor from opening the lockfile;
        # re-checking the process avoids deleting a lock while Unity is starting.
        if probe(unity) != "not_running":
            return "held"
        if _KERNEL32.DeleteFileW(str(lock_path)):
            return "removed"
        err = ctypes.get_last_error()
        if err in (2, 3):
            return "missing"
        if err in (5, 32, 33):
            return "held"
        return f"failed:{err}"
    finally:
        _KERNEL32.CloseHandle(handle)


def reconcile_unity_project_state(unity, *, process_probe=None):
    """Return closed / open / stale_removed after safely reconciling the lockfile."""
    unity = Path(unity)
    lock_path = unity / "Temp" / "UnityLockfile"
    lock_exists = os.path.lexists(str(lock_path))
    if os.name != "nt":
        return "open" if lock_exists else "closed"
    probe = process_probe or _windows_unity_process_state
    process_state = probe(unity)
    if lock_exists:
        if process_state != "not_running":
            return "open"
        outcome = _remove_stale_lock_windows(unity, lock_path, probe)
        if outcome == "removed":
            print(
                "KAIHEN_PROGRESS: 残存した Temp/UnityLockfile を除去しました"
                "（対象プロジェクトのUnityプロセスなし）",
                flush=True,
            )
            return "stale_removed"
        if outcome == "missing":
            return "closed" if probe(unity) == "not_running" else "open"
        if outcome.startswith("failed:"):
            print(
                f"warning: 残存した Temp/UnityLockfile を除去できませんでした: {outcome[7:]}",
                file=sys.stderr,
                flush=True,
            )
        return "open"
    if process_state in ("running", "unknown"):
        return "open"
    return "closed"


def unity_project_is_open(unity):
    return reconcile_unity_project_state(unity) == "open"
