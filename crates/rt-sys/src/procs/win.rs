//! Processes on Windows (see the parent module).

use super::{Details, Launch, Process};
use std::collections::HashSet;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_INVALID_PARAMETER, FILETIME, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM, WAIT_TIMEOUT,
};
use windows_sys::Win32::Security::{
    EqualSid, GetTokenInformation, TokenElevation, TokenUser, TOKEN_DUPLICATE, TOKEN_ELEVATION, TOKEN_QUERY, TOKEN_USER,
};
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock};
use windows_sys::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, GetCurrentProcess, GetExitCodeProcess, GetProcessTimes,
    InitializeProcThreadAttributeList, OpenProcess, OpenProcessToken, TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
    CREATE_UNICODE_ENVIRONMENT, EXTENDED_STARTUPINFO_PRESENT, LPPROC_THREAD_ATTRIBUTE_LIST, NORMAL_PRIORITY_CLASS, PROCESS_CREATE_PROCESS,
    PROCESS_INFORMATION, PROCESS_QUERY_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SUSPEND_RESUME, PROCESS_SYNCHRONIZE,
    PROCESS_TERMINATE, PROCESS_VM_READ, PROC_THREAD_ATTRIBUTE_PARENT_PROCESS, STARTUPINFOEXW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetShellWindow, GetWindowLongW, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, GWL_EXSTYLE, GWL_STYLE, WM_CLOSE,
    WS_DISABLED, WS_EX_TOOLWINDOW,
};

#[link(name = "ntdll")]
extern "system" {
    fn NtQueryInformationProcess(process: HANDLE, class: u32, info: *mut c_void, len: u32, returned: *mut u32) -> i32;
    fn NtSuspendProcess(process: HANDLE) -> i32;
    fn NtResumeProcess(process: HANDLE) -> i32;
}

/// `ProcessBasicInformation` and `ProcessCommandLineInformation`.
const BASIC: u32 = 0;
const COMMAND_LINE: u32 = 60;

/// How long processes have to end once ended.
const END_WAIT: Duration = Duration::from_secs(5);

/// `STILL_ACTIVE`: the exit code of a process that runs.
const STILL_ACTIVE: u32 = 259;

/// `UNICODE_STRING`.
#[repr(C)]
struct UnicodeString {
    length: u16,
    maximum: u16,
    buffer: *const u16,
}

/// `PROCESS_BASIC_INFORMATION`.
#[repr(C)]
struct BasicInformation {
    exit_status: isize,
    peb: usize,
    affinity: usize,
    priority: isize,
    id: usize,
    parent: usize,
}

/// A process handle, closed when dropped.
struct Handle(HANDLE);

impl Handle {
    fn open(rights: u32, id: u32) -> Option<Handle> {
        // SAFETY: opening a process by id; the handle is closed on drop.
        let h = unsafe { OpenProcess(rights, 0, id) };
        (!h.is_null()).then_some(Handle(h))
    }

    /// Waits for the process to end, up to `wait`: true when it did.
    fn ended(&self, wait: Duration) -> bool {
        // SAFETY: a handle opened with SYNCHRONIZE.
        unsafe { WaitForSingleObject(self.0, wait.as_millis() as u32) != WAIT_TIMEOUT }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by `open` and is closed once.
        unsafe { CloseHandle(self.0) };
    }
}

pub fn processes() -> Vec<Process> {
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::QueryFullProcessImageNameW;
    let mut found = Vec::new();
    let mut buf = vec![0u16; 32768];
    // SAFETY: the snapshot and every process handle are closed; the
    // buffers are passed with their sizes.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return found;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot, &mut entry) != 0;
        while more {
            if let Some(process) = Handle::open(PROCESS_QUERY_LIMITED_INFORMATION, entry.th32ProcessID) {
                let mut len = buf.len() as u32;
                if QueryFullProcessImageNameW(process.0, 0, buf.as_mut_ptr(), &mut len) != 0 {
                    let name_len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
                    let name = String::from_utf16_lossy(&entry.szExeFile[..name_len]);
                    let path = PathBuf::from(String::from_utf16_lossy(&buf[..len as usize]));
                    found.push(Process { id: entry.th32ProcessID, name, path, parent: entry.th32ParentProcessID });
                }
            }
            more = Process32NextW(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
    found
}

/// The command line and working folder of a process.
pub fn launch_of(id: u32) -> Option<Launch> {
    let process = Handle::open(PROCESS_QUERY_LIMITED_INFORMATION, id)?;
    // UNICODE_STRING and up to 32767 characters after it; u64 for the alignment.
    let mut buf = vec![0u64; 8200];
    let mut got = 0u32;
    // SAFETY: the buffer is passed with its size in bytes; Windows puts the
    // string after the UNICODE_STRING, inside the buffer.
    let command_line = unsafe {
        if NtQueryInformationProcess(process.0, COMMAND_LINE, buf.as_mut_ptr().cast(), (buf.len() * 8) as u32, &mut got) != 0 {
            return None;
        }
        let s = &*(buf.as_ptr() as *const UnicodeString);
        if s.buffer.is_null() {
            return None;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(s.buffer, s.length as usize / 2))
    };
    Some(Launch { command_line, dir: working_dir(id) })
}

/// The working folder of a process, from its PEB (`ProcessParameters`
/// `CurrentDirectory`); None when it cannot be read.
#[cfg(target_pointer_width = "64")]
fn working_dir(id: u32) -> Option<PathBuf> {
    let process = Handle::open(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, id)?;
    // SAFETY: every read is of another process's memory into a local of the
    // size given; a failed read returns None.
    unsafe {
        let read = |at: usize, into: *mut c_void, size: usize| -> bool {
            ReadProcessMemory(process.0, at as *const c_void, into, size, std::ptr::null_mut()) != 0
        };
        let mut basic: BasicInformation = std::mem::zeroed();
        let size = std::mem::size_of::<BasicInformation>() as u32;
        if NtQueryInformationProcess(process.0, BASIC, (&mut basic as *mut BasicInformation).cast(), size, std::ptr::null_mut()) != 0 {
            return None;
        }
        // PEB.ProcessParameters (0x20) and its CurrentDirectory.DosPath (0x38).
        let mut params = 0usize;
        if basic.peb == 0 || !read(basic.peb + 0x20, (&mut params as *mut usize).cast(), 8) || params == 0 {
            return None;
        }
        let mut dir = UnicodeString { length: 0, maximum: 0, buffer: std::ptr::null() };
        if !read(params + 0x38, (&mut dir as *mut UnicodeString).cast(), std::mem::size_of::<UnicodeString>()) || dir.buffer.is_null() {
            return None;
        }
        let mut text = vec![0u16; dir.length as usize / 2];
        if !read(dir.buffer as usize, text.as_mut_ptr().cast(), text.len() * 2) {
            return None;
        }
        let text = String::from_utf16_lossy(&text);
        (!text.is_empty()).then(|| PathBuf::from(text))
    }
}

#[cfg(not(target_pointer_width = "64"))]
fn working_dir(_id: u32) -> Option<PathBuf> {
    None
}

/// The user of a token, its SID kept in an aligned buffer.
fn token_user(token: HANDLE) -> Option<Vec<u64>> {
    let mut buf = vec![0u64; 64];
    let mut len = 0u32;
    // SAFETY: the buffer is as large as stated; `token` is open.
    let ok = unsafe { GetTokenInformation(token, TokenUser, buf.as_mut_ptr().cast(), (buf.len() * 8) as u32, &mut len) } != 0;
    ok.then_some(buf)
}

/// The user of a process (its token's), when it can be read.
fn user_of(process: HANDLE) -> Option<Vec<u64>> {
    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: the token is closed below.
    unsafe {
        if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let user = token_user(token);
        CloseHandle(token);
        user
    }
}

fn same_user(a: &[u64], b: &[u64]) -> bool {
    // SAFETY: both buffers hold a TOKEN_USER.
    unsafe {
        let (a, b) = (&*(a.as_ptr() as *const TOKEN_USER), &*(b.as_ptr() as *const TOKEN_USER));
        EqualSid(a.User.Sid, b.User.Sid) != 0
    }
}

/// This program's own user, read once.
fn own_user() -> Option<&'static [u64]> {
    static ME: std::sync::OnceLock<Option<Vec<u64>>> = std::sync::OnceLock::new();
    // SAFETY: the pseudo-handle of this process.
    ME.get_or_init(|| user_of(unsafe { GetCurrentProcess() })).as_deref()
}

/// The user of this desktop, read once: the one Explorer runs for. It is
/// this program's own unless it was elevated with another account (a
/// standard user's UAC asks for an administrator's password).
fn my_user() -> Option<&'static [u64]> {
    static DESKTOP: std::sync::OnceLock<Option<Vec<u64>>> = std::sync::OnceLock::new();
    DESKTOP
        .get_or_init(|| {
            let shell = shell_process();
            let from_shell =
                (shell != 0).then(|| Handle::open(PROCESS_QUERY_LIMITED_INFORMATION, shell)).flatten().and_then(|h| user_of(h.0));
            from_shell.or_else(|| own_user().map(<[u64]>::to_vec))
        })
        .as_deref()
}

pub fn other_account() -> bool {
    matches!((own_user(), my_user()), (Some(a), Some(b)) if !same_user(a, b))
}

fn session_of(id: u32) -> Option<u32> {
    use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    let mut session = 0u32;
    // SAFETY: an out value.
    (unsafe { ProcessIdToSessionId(id, &mut session) } != 0).then_some(session)
}

pub fn details(id: u32) -> Details {
    use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    let mut d =
        Details { this_session: session_of(id).is_some() && session_of(id) == session_of(std::process::id()), ..Details::default() };
    let Some(process) = Handle::open(PROCESS_QUERY_LIMITED_INFORMATION, id) else { return d };
    // SAFETY: every out value is as large as stated; the token is closed.
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(process.0, TOKEN_QUERY, &mut token) != 0 {
            if let (Some(user), Some(me)) = (token_user(token), my_user()) {
                d.mine = Some(same_user(&user, me));
            }
            let mut e = TOKEN_ELEVATION { TokenIsElevated: 0 };
            let mut len = 0u32;
            let size = std::mem::size_of::<TOKEN_ELEVATION>() as u32;
            if GetTokenInformation(token, TokenElevation, (&mut e as *mut TOKEN_ELEVATION).cast(), size, &mut len) != 0 {
                d.elevated = Some(e.TokenIsElevated != 0);
            }
            CloseHandle(token);
        }
        let mut m: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        m.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if GetProcessMemoryInfo(process.0, &mut m, m.cb) != 0 {
            d.memory = Some(m.WorkingSetSize as u64);
        }
        let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
        if GetProcessTimes(process.0, &mut created, &mut exited, &mut kernel, &mut user) != 0 {
            d.started = Some((u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime));
        }
    }
    d
}

pub fn exists(id: u32) -> bool {
    let Some(process) = Handle::open(PROCESS_QUERY_LIMITED_INFORMATION, id) else { return false };
    let mut code = 0u32;
    // SAFETY: an out value; the handle is open.
    unsafe { GetExitCodeProcess(process.0, &mut code) != 0 && code == STILL_ACTIVE }
}

/// The visible top-level windows: (window, process, enabled).
fn windows() -> Vec<(HWND, u32, bool)> {
    unsafe extern "system" fn each(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the vector `windows` passes, alive for the call;
        // `hwnd` is a window Windows gives this callback.
        unsafe {
            let out = &mut *(data as *mut Vec<(HWND, u32, bool)>);
            if IsWindowVisible(hwnd) != 0 && (GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW) == 0 {
                let mut pid = 0u32;
                GetWindowThreadProcessId(hwnd, &mut pid);
                out.push((hwnd, pid, (GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_DISABLED) == 0));
            }
        }
        1
    }
    let mut found: Vec<(HWND, u32, bool)> = Vec::new();
    // SAFETY: the callback only uses `found` during the call.
    unsafe { EnumWindows(Some(each), &mut found as *mut _ as LPARAM) };
    found
}

pub fn with_windows() -> HashSet<u32> {
    windows().into_iter().map(|(_, pid, _)| pid).collect()
}

pub fn close_within(ids: &[u32], wait: Duration) -> Vec<u32> {
    let rights = PROCESS_SYNCHRONIZE | PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION;
    let mut handles: Vec<(u32, Handle)> = Vec::new();
    for &id in ids {
        match Handle::open(rights, id) {
            Some(h) => handles.push((id, h)),
            // SAFETY: no arguments. Gone already: an invalid parameter.
            None if unsafe { GetLastError() } == ERROR_INVALID_PARAMETER => {}
            None => return ids.to_vec(),
        }
    }
    let asked: Vec<HWND> = windows().into_iter().filter(|(_, pid, _)| ids.contains(pid)).map(|(w, _, _)| w).collect();
    for &w in &asked {
        // SAFETY: asking a window to close; a window that is gone ignores it.
        unsafe { PostMessageW(w, WM_CLOSE, 0, 0) };
    }
    if !asked.is_empty() {
        let until = Instant::now() + wait;
        for (_, h) in &handles {
            h.ended(until.saturating_duration_since(Instant::now()));
        }
    }
    let shown = windows();
    let alive: Vec<&(u32, Handle)> = handles.iter().filter(|(_, h)| !h.ended(Duration::ZERO)).collect();
    // A window still there, enabled: the app is left as it is.
    if alive.iter().any(|(id, _)| shown.iter().any(|(_, pid, enabled)| pid == id && *enabled)) {
        return alive.iter().map(|(id, _)| *id).collect();
    }
    terminate(alive.into_iter().map(|(id, h)| (*id, h)))
}

/// Ends the processes given, and returns those that did not end.
fn terminate<'a>(handles: impl Iterator<Item = (u32, &'a Handle)>) -> Vec<u32> {
    let mut left = Vec::new();
    for (id, h) in handles {
        // SAFETY: a handle opened with PROCESS_TERMINATE.
        let ended = unsafe { TerminateProcess(h.0, 1) } != 0 && h.ended(END_WAIT);
        if !ended {
            left.push(id);
        }
    }
    left
}

pub fn end(ids: &[u32]) -> Vec<u32> {
    let rights = PROCESS_SYNCHRONIZE | PROCESS_TERMINATE;
    let mut left = Vec::new();
    let mut handles = Vec::new();
    for &id in ids {
        match Handle::open(rights, id) {
            Some(h) => handles.push((id, h)),
            // SAFETY: no arguments. Gone already: an invalid parameter.
            None if unsafe { GetLastError() } == ERROR_INVALID_PARAMETER => {}
            None => left.push(id),
        }
    }
    left.extend(terminate(handles.iter().map(|(id, h)| (*id, h))));
    left
}

pub fn suspend(id: u32) -> bool {
    // SAFETY: a handle opened with PROCESS_SUSPEND_RESUME.
    Handle::open(PROCESS_SUSPEND_RESUME, id).is_some_and(|h| unsafe { NtSuspendProcess(h.0) } >= 0)
}

pub fn resume(id: u32) -> bool {
    // SAFETY: a handle opened with PROCESS_SUSPEND_RESUME.
    Handle::open(PROCESS_SUSPEND_RESUME, id).is_some_and(|h| unsafe { NtResumeProcess(h.0) } >= 0)
}

pub fn shell_process() -> u32 {
    let mut pid = 0u32;
    // SAFETY: GetShellWindow takes nothing; a null window gives pid 0.
    unsafe {
        let w = GetShellWindow();
        if !w.is_null() {
            GetWindowThreadProcessId(w, &mut pid);
        }
    }
    pid
}

pub fn description(path: &Path) -> Option<String> {
    version_text(path, "FileDescription")
}

pub fn company(path: &Path) -> Option<String> {
    version_text(path, "CompanyName")
}

/// A text of a program's version information (`FileDescription`,
/// `CompanyName`…), in its first language, else in English.
fn version_text(path: &Path, field: &str) -> Option<String> {
    use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
    let file: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().chain([0]).collect();
    let text = |s: &str| -> Vec<u16> { s.encode_utf16().chain([0]).collect() };
    // SAFETY: the buffer is as large as the size asked; every pointer
    // VerQueryValueW gives points into it, with the length it gives.
    unsafe {
        let size = GetFileVersionInfoSizeW(file.as_ptr(), std::ptr::null_mut());
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(file.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
            return None;
        }
        // The first language and code page, then the description in it.
        let mut ptr: *mut c_void = std::ptr::null_mut();
        let mut len = 0u32;
        let pages = if VerQueryValueW(data.as_ptr().cast(), text(r"\VarFileInfo\Translation").as_ptr(), &mut ptr, &mut len) != 0 && len >= 4
        {
            let p = ptr as *const u16;
            vec![(*p, *p.add(1))]
        } else {
            Vec::new()
        };
        for (lang, page) in pages.into_iter().chain([(0x0409, 0x04B0), (0x0409, 0x04E4)]) {
            let key = text(&format!(r"\StringFileInfo\{lang:04x}{page:04x}\{field}"));
            if VerQueryValueW(data.as_ptr().cast(), key.as_ptr(), &mut ptr, &mut len) != 0 && len > 0 {
                let s = std::slice::from_raw_parts(ptr as *const u16, len as usize);
                // The length can run past the text's end (some files say so): up to the first NUL.
                let s = String::from_utf16_lossy(s).split('\0').next().unwrap_or("").trim().to_string();
                if !s.is_empty() {
                    return Some(s);
                }
            }
        }
    }
    None
}

/// The environment of the user the program runs as, as it is now in the
/// registry (an update may have changed PATH), as `CreateEnvironmentBlock`
/// makes it; null: this process's. It is the parent's user, not always this
/// process's: an rpause elevated with another account (`Admin`) starts the
/// desktop user's programs, and with its own LOCALAPPDATA a browser would open
/// a new, empty profile.
struct Environment(*mut c_void);

impl Environment {
    fn of(process: HANDLE) -> Environment {
        let mut token: HANDLE = std::ptr::null_mut();
        let mut block: *mut c_void = std::ptr::null_mut();
        // SAFETY: the process's token, closed below; the block is freed on drop.
        unsafe {
            if OpenProcessToken(process, TOKEN_QUERY | TOKEN_DUPLICATE, &mut token) != 0 {
                if CreateEnvironmentBlock(&mut block, token, 0) == 0 {
                    block = std::ptr::null_mut();
                }
                CloseHandle(token);
            }
        }
        Environment(block)
    }
}

impl Drop for Environment {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: a block from CreateEnvironmentBlock, freed once.
            unsafe { DestroyEnvironmentBlock(self.0) };
        }
    }
}

pub fn start(launch: &Launch, parent: u32) -> Result<(), String> {
    let by = [parent, shell_process()]
        .into_iter()
        .filter(|&p| p != 0)
        .find_map(|p| Handle::open(PROCESS_CREATE_PROCESS | PROCESS_QUERY_LIMITED_INFORMATION, p));
    let mut line: Vec<u16> = launch.command_line.encode_utf16().chain([0]).collect();
    let dir: Option<Vec<u16>> =
        launch.dir.as_ref().filter(|d| d.is_dir()).map(|d| d.as_os_str().to_string_lossy().encode_utf16().chain([0]).collect());
    // SAFETY: the pseudo handle of this process needs no closing.
    let env = Environment::of(by.as_ref().map_or_else(|| unsafe { GetCurrentProcess() }, |h| h.0));
    // SAFETY: the attribute list lives in `list` for the whole call and is
    // deleted below; the parent handle outlives CreateProcessW; the command
    // line is a writable NUL-terminated buffer; the handles returned are closed.
    unsafe {
        let mut info: STARTUPINFOEXW = std::mem::zeroed();
        info.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
        let mut flags = CREATE_UNICODE_ENVIRONMENT;
        let mut list: Vec<u64> = Vec::new();
        let mut parent_handle: HANDLE = std::ptr::null_mut();
        if let Some(by) = &by {
            let mut size = 0usize;
            InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut size);
            list = vec![0u64; size.div_ceil(8)];
            let attributes = list.as_mut_ptr() as LPPROC_THREAD_ATTRIBUTE_LIST;
            parent_handle = by.0;
            if InitializeProcThreadAttributeList(attributes, 1, 0, &mut size) != 0
                && UpdateProcThreadAttribute(
                    attributes,
                    0,
                    PROC_THREAD_ATTRIBUTE_PARENT_PROCESS as usize,
                    (&parent_handle as *const HANDLE).cast(),
                    std::mem::size_of::<HANDLE>(),
                    std::ptr::null_mut(),
                    std::ptr::null(),
                ) != 0
            {
                info.lpAttributeList = attributes;
                flags |= EXTENDED_STARTUPINFO_PRESENT;
            }
        }
        if info.lpAttributeList.is_null() {
            // No parent to take after: not this task's low priority.
            flags |= NORMAL_PRIORITY_CLASS;
        }
        let mut made: PROCESS_INFORMATION = std::mem::zeroed();
        let ok = CreateProcessW(
            std::ptr::null(),
            line.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            flags,
            env.0,
            dir.as_ref().map_or(std::ptr::null(), |d| d.as_ptr()),
            &info.StartupInfo,
            &mut made,
        ) != 0;
        let error = std::io::Error::last_os_error();
        if !info.lpAttributeList.is_null() {
            DeleteProcThreadAttributeList(info.lpAttributeList);
        }
        let _ = (&list, parent_handle);
        if !ok {
            return Err(error.to_string());
        }
        CloseHandle(made.hThread);
        CloseHandle(made.hProcess);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A real program is started, read, closed (it has no window: ended) and
    /// started again with the same command line in the same folder.
    #[test]
    fn a_program_is_read_closed_and_started_again() {
        let dir = std::env::current_dir().unwrap();
        let mut child = std::process::Command::new("ping.exe")
            .args(["-n", "30", "127.0.0.1"])
            .current_dir(&dir)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let id = child.id();
        // The command line is there as soon as the process is.
        let launch = launch_of(id).unwrap();
        assert!(launch.command_line.ends_with("ping.exe\" -n 30 127.0.0.1"), "{launch:?}");
        let seen = launch.dir.as_ref().map(|d| d.display().to_string().trim_end_matches('\\').to_lowercase());
        assert_eq!(seen, Some(dir.display().to_string().trim_end_matches('\\').to_lowercase()));
        assert!(super::super::close(&[id]).is_empty());
        assert!(child.wait().is_ok());
        // Again: a short one, started as a child of this test.
        let again = Launch { command_line: "cmd.exe /d /c exit 0".into(), dir: Some(dir) };
        start(&again, std::process::id()).unwrap();
        assert!(start(&Launch { command_line: r"C:\no\such\program.exe".into(), dir: None }, 0).is_err());
    }

    #[test]
    fn descriptions_of_programs() {
        let windir = std::env::var("windir").unwrap_or_else(|_| r"C:\Windows".into());
        let notepad = Path::new(&windir).join("System32").join("notepad.exe");
        assert_eq!(description(&notepad).as_deref(), Some("Notepad"));
        assert_eq!(description(Path::new(r"C:\no\such.exe")), None);
    }

    /// Notepad with text not saved asks whether to save: then neither it nor
    /// the program without a window beside it is ended. It shows a window
    /// and the question for a moment: `--ignored`.
    #[test]
    #[ignore]
    fn nothing_is_ended_when_one_asks_something() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowExW, SendMessageW, WM_CHAR};
        let mut pad = std::process::Command::new("notepad.exe").spawn().unwrap();
        let mut ping =
            std::process::Command::new("ping.exe").args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        let window = loop {
            if let Some((w, _, _)) = windows().into_iter().find(|(_, pid, _)| *pid == pad.id()) {
                break w;
            }
            assert!(Instant::now() < until, "no window");
            std::thread::sleep(Duration::from_millis(100));
        };
        let edit: Vec<u16> = "Edit".encode_utf16().chain([0]).collect();
        // SAFETY: Notepad's own window and its edit box; a character typed.
        unsafe {
            let field = FindWindowExW(window, std::ptr::null_mut(), edit.as_ptr(), std::ptr::null());
            SendMessageW(field, WM_CHAR, 'x' as usize, 0);
        }
        let left = super::super::close(&[pad.id(), ping.id()]);
        let alive = |c: &mut std::process::Child| c.try_wait().unwrap().is_none();
        let (pad_alive, ping_alive) = (alive(&mut pad), alive(&mut ping));
        let _ = pad.kill();
        let _ = ping.kill();
        assert_eq!(left.len(), 2, "{left:?}");
        assert!(pad_alive && ping_alive);
    }

    /// Notepad started as Explorer's child, then closed by its window. It
    /// shows a window for a moment: `--ignored`.
    #[test]
    #[ignore]
    fn a_program_with_a_window_closes_when_asked() {
        let notepads = || -> Vec<(u32, u32)> {
            processes().into_iter().filter(|p| p.name.eq_ignore_ascii_case("notepad.exe")).map(|p| (p.id, p.parent)).collect()
        };
        let shell = shell_process();
        let before = notepads();
        start(&Launch { command_line: "notepad.exe".into(), dir: None }, 0).unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        let id = loop {
            let shown = windows();
            let new = notepads().into_iter().find(|p| !before.contains(p));
            if let Some((id, parent)) = new.filter(|(id, _)| shown.iter().any(|(_, pid, _)| pid == id)) {
                break (id, parent);
            }
            assert!(Instant::now() < until, "no window");
            std::thread::sleep(Duration::from_millis(100));
        };
        let (id, parent) = id;
        assert_eq!(parent, shell);
        let started = Instant::now();
        assert!(super::super::close(&[id]).is_empty());
        // By its window, not ended after the wait.
        assert!(started.elapsed() < super::super::CLOSE_WAIT, "{:?}", started.elapsed());
    }
}
