//! The services of Windows: which are running, which processes they run in,
//! and stopping, pausing, resuming and starting them through the Service
//! Control Manager. Used by rpause. Changing a service needs administrator
//! rights; reading them does not. Linux has none here (empty list, errors).

use std::path::PathBuf;
use std::time::Duration;

/// Where a service is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Running,
    Paused,
    /// Starting, stopping, pausing or resuming.
    Pending,
    Stopped,
}

/// A service that runs (or is paused).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Service {
    /// Its name (the key under `Services`): what the control manager knows it by.
    pub name: String,
    /// The name Windows shows.
    pub display: String,
    /// The process it runs in (0: none yet).
    pub pid: u32,
    pub state: State,
    /// It takes a stop, and a pause, now.
    pub can_stop: bool,
    pub can_pause: bool,
    /// It shares its process with other services (`svchost`).
    pub shared: bool,
    /// Its command line, as configured.
    pub command: String,
}

/// How long a service has to reach the state asked for.
pub const SERVICE_WAIT: Duration = Duration::from_secs(30);

/// The program of a service's command line: the quoted part, or up to the
/// first `.exe`, with `%Variables%` expanded by `expand`.
pub fn program(command: &str, expand: &dyn Fn(&str) -> String) -> Option<PathBuf> {
    let c = command.trim();
    let raw = if let Some(rest) = c.strip_prefix('"') {
        rest.split('"').next()?.to_string()
    } else {
        let lower = c.to_lowercase();
        match lower.find(".exe") {
            Some(i) => c[..i + 4].to_string(),
            None => c.split(' ').next()?.to_string(),
        }
    };
    let raw = expand(&raw);
    // `\??\C:\…` and `\SystemRoot\…`, as some services are written.
    let raw = raw.strip_prefix(r"\??\").unwrap_or(&raw).to_string();
    let raw = match raw.get(..12) {
        Some(p) if p.eq_ignore_ascii_case(r"\SystemRoot\") => expand(&format!("%SystemRoot%\\{}", &raw[12..])),
        _ => raw,
    };
    (!raw.is_empty()).then(|| PathBuf::from(raw))
}

#[cfg(windows)]
mod imp {
    use super::{Service, State};
    use std::ptr::{null, null_mut};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::System::Services::{
        CloseServiceHandle, ControlService, EnumDependentServicesW, EnumServicesStatusExW, OpenSCManagerW, OpenServiceW,
        QueryServiceConfigW, QueryServiceStatusEx, StartServiceW, ENUM_SERVICE_STATUSW, ENUM_SERVICE_STATUS_PROCESSW,
        QUERY_SERVICE_CONFIGW, SC_ENUM_PROCESS_INFO, SC_HANDLE, SC_MANAGER_CONNECT, SC_MANAGER_ENUMERATE_SERVICE, SC_STATUS_PROCESS_INFO,
        SERVICE_ACCEPT_PAUSE_CONTINUE, SERVICE_ACCEPT_STOP, SERVICE_ACTIVE, SERVICE_CONTROL_CONTINUE, SERVICE_CONTROL_PAUSE,
        SERVICE_CONTROL_STOP, SERVICE_ENUMERATE_DEPENDENTS, SERVICE_PAUSED, SERVICE_PAUSE_CONTINUE, SERVICE_QUERY_CONFIG,
        SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_START, SERVICE_STATUS, SERVICE_STATUS_PROCESS, SERVICE_STOP, SERVICE_STOPPED,
        SERVICE_WIN32, SERVICE_WIN32_SHARE_PROCESS,
    };

    struct Handle(SC_HANDLE);

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: the handle is ours, closed once.
            unsafe { CloseServiceHandle(self.0) };
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    fn error() -> String {
        std::io::Error::last_os_error().to_string()
    }

    /// SAFETY: `p` is null or a NUL-terminated UTF-16 string.
    unsafe fn string(p: *const u16) -> String {
        if p.is_null() {
            return String::new();
        }
        let mut n = 0;
        while *p.add(n) != 0 {
            n += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
    }

    fn manager(access: u32) -> Result<Handle, String> {
        // SAFETY: null names: this machine, the active database.
        let h = unsafe { OpenSCManagerW(null(), null(), access) };
        if h.is_null() {
            Err(error())
        } else {
            Ok(Handle(h))
        }
    }

    fn open(name: &str, access: u32) -> Result<Handle, String> {
        let scm = manager(SC_MANAGER_CONNECT)?;
        let n = wide(name);
        // SAFETY: valid handle and name.
        let h = unsafe { OpenServiceW(scm.0, n.as_ptr(), access) };
        if h.is_null() {
            Err(error())
        } else {
            Ok(Handle(h))
        }
    }

    fn state_of(code: u32) -> State {
        match code {
            SERVICE_RUNNING => State::Running,
            SERVICE_PAUSED => State::Paused,
            SERVICE_STOPPED => State::Stopped,
            _ => State::Pending,
        }
    }

    fn status(svc: &Handle) -> Option<SERVICE_STATUS_PROCESS> {
        // SAFETY: plain data; zeroed is valid.
        let mut s: SERVICE_STATUS_PROCESS = unsafe { std::mem::zeroed() };
        let mut need = 0u32;
        let size = std::mem::size_of::<SERVICE_STATUS_PROCESS>() as u32;
        // SAFETY: the structure the level asks for, with its size.
        let ok =
            unsafe { QueryServiceStatusEx(svc.0, SC_STATUS_PROCESS_INFO, (&mut s as *mut SERVICE_STATUS_PROCESS).cast(), size, &mut need) };
        (ok != 0).then_some(s)
    }

    /// The command line of a service, as configured.
    fn command(scm: &Handle, name: &str) -> String {
        let n = wide(name);
        // SAFETY: valid handle and name; closed on drop.
        let h = unsafe { OpenServiceW(scm.0, n.as_ptr(), SERVICE_QUERY_CONFIG) };
        if h.is_null() {
            return String::new();
        }
        let svc = Handle(h);
        let mut need = 0u32;
        // SAFETY: asking for the size.
        unsafe { QueryServiceConfigW(svc.0, null_mut(), 0, &mut need) };
        let mut buf = vec![0u64; (need as usize).div_ceil(8).max(1)];
        // SAFETY: the buffer has `need` bytes at least.
        if unsafe { QueryServiceConfigW(svc.0, buf.as_mut_ptr().cast(), (buf.len() * 8) as u32, &mut need) } == 0 {
            return String::new();
        }
        // SAFETY: the buffer holds the structure and the strings it points to.
        unsafe { string((*(buf.as_ptr() as *const QUERY_SERVICE_CONFIGW)).lpBinaryPathName) }
    }

    pub fn list() -> Vec<Service> {
        let Ok(scm) = manager(SC_MANAGER_CONNECT | SC_MANAGER_ENUMERATE_SERVICE) else { return Vec::new() };
        let (mut need, mut count, mut resume) = (0u32, 0u32, 0u32);
        // SAFETY: asking for the size.
        unsafe {
            EnumServicesStatusExW(
                scm.0,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                SERVICE_ACTIVE,
                null_mut(),
                0,
                &mut need,
                &mut count,
                &mut resume,
                null(),
            )
        };
        // Room for a few services more, started meanwhile.
        let mut buf = vec![0u64; (need as usize).div_ceil(8) + 1024];
        resume = 0;
        // SAFETY: the buffer is passed with its size in bytes.
        let ok = unsafe {
            EnumServicesStatusExW(
                scm.0,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                SERVICE_ACTIVE,
                buf.as_mut_ptr().cast(),
                (buf.len() * 8) as u32,
                &mut need,
                &mut count,
                &mut resume,
                null(),
            )
        };
        if ok == 0 {
            return Vec::new();
        }
        // SAFETY: `count` structures at the start of the buffer, their strings after them.
        let found = unsafe { std::slice::from_raw_parts(buf.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW, count as usize) };
        found
            .iter()
            .map(|e| {
                let s = &e.ServiceStatusProcess;
                // SAFETY: strings inside the buffer.
                let (name, display) = unsafe { (string(e.lpServiceName), string(e.lpDisplayName)) };
                let command = command(&scm, &name);
                Service {
                    name,
                    display,
                    pid: s.dwProcessId,
                    state: state_of(s.dwCurrentState),
                    can_stop: s.dwControlsAccepted & SERVICE_ACCEPT_STOP != 0,
                    can_pause: s.dwControlsAccepted & SERVICE_ACCEPT_PAUSE_CONTINUE != 0,
                    shared: s.dwServiceType & SERVICE_WIN32_SHARE_PROCESS != 0,
                    command,
                }
            })
            .collect()
    }

    pub fn state(name: &str) -> Option<State> {
        let svc = open(name, SERVICE_QUERY_STATUS).ok()?;
        status(&svc).map(|s| state_of(s.dwCurrentState))
    }

    pub fn dependents(name: &str) -> Result<Vec<String>, String> {
        let svc = open(name, SERVICE_ENUMERATE_DEPENDENTS)?;
        let (mut need, mut count) = (0u32, 0u32);
        // SAFETY: asking for the size (it fails with "more data" when there are some).
        let none = unsafe { EnumDependentServicesW(svc.0, SERVICE_ACTIVE, null_mut(), 0, &mut need, &mut count) } != 0;
        if none || need == 0 {
            return Ok(Vec::new());
        }
        let mut buf = vec![0u64; (need as usize).div_ceil(8) + 1];
        // SAFETY: the buffer is passed with its size in bytes.
        if unsafe { EnumDependentServicesW(svc.0, SERVICE_ACTIVE, buf.as_mut_ptr().cast(), (buf.len() * 8) as u32, &mut need, &mut count) }
            == 0
        {
            return Err(error());
        }
        // SAFETY: `count` structures at the start of the buffer, their strings after them.
        let found = unsafe { std::slice::from_raw_parts(buf.as_ptr() as *const ENUM_SERVICE_STATUSW, count as usize) };
        // SAFETY: strings inside the buffer.
        Ok(found.iter().map(|e| unsafe { string(e.lpServiceName) }).collect())
    }

    /// Sends `control` and waits for `target`, up to `wait`.
    fn control(name: &str, access: u32, control: u32, target: State, wait: Duration) -> Result<(), String> {
        let svc = open(name, access | SERVICE_QUERY_STATUS)?;
        if status(&svc).is_some_and(|s| state_of(s.dwCurrentState) == target) {
            return Ok(());
        }
        // SAFETY: plain data, filled by the call.
        let mut s: SERVICE_STATUS = unsafe { std::mem::zeroed() };
        // SAFETY: valid handle and structure.
        if unsafe { ControlService(svc.0, control, &mut s) } == 0 {
            return Err(error());
        }
        reach(&svc, target, wait)
    }

    fn reach(svc: &Handle, target: State, wait: Duration) -> Result<(), String> {
        let until = Instant::now() + wait;
        loop {
            match status(svc).map(|s| state_of(s.dwCurrentState)) {
                Some(s) if s == target => return Ok(()),
                None => return Err(error()),
                _ if Instant::now() >= until => return Err(format!("{target:?} not reached in {} s", wait.as_secs())),
                _ => std::thread::sleep(Duration::from_millis(250)),
            }
        }
    }

    pub fn stop(name: &str, wait: Duration) -> Result<(), String> {
        control(name, SERVICE_STOP, SERVICE_CONTROL_STOP, State::Stopped, wait)
    }

    pub fn pause(name: &str, wait: Duration) -> Result<(), String> {
        control(name, SERVICE_PAUSE_CONTINUE, SERVICE_CONTROL_PAUSE, State::Paused, wait)
    }

    pub fn resume(name: &str, wait: Duration) -> Result<(), String> {
        control(name, SERVICE_PAUSE_CONTINUE, SERVICE_CONTROL_CONTINUE, State::Running, wait)
    }

    pub fn start(name: &str, wait: Duration) -> Result<(), String> {
        let svc = open(name, SERVICE_START | SERVICE_QUERY_STATUS)?;
        if status(&svc).is_some_and(|s| state_of(s.dwCurrentState) == State::Running) {
            return Ok(());
        }
        // SAFETY: valid handle; no arguments.
        if unsafe { StartServiceW(svc.0, 0, null()) } == 0 {
            return Err(error());
        }
        reach(&svc, State::Running, wait)
    }

    pub fn expand(s: &str) -> String {
        use windows_sys::Win32::System::Environment::ExpandEnvironmentStringsW;
        let w = wide(s);
        let mut buf = vec![0u16; 32768];
        // SAFETY: the buffer is passed with its length in characters.
        let n = unsafe { ExpandEnvironmentStringsW(w.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) } as usize;
        if n == 0 || n > buf.len() {
            return s.to_string();
        }
        String::from_utf16_lossy(&buf[..n - 1])
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{Service, State};
    use std::time::Duration;

    const NONE: &str = "no services here";

    pub fn list() -> Vec<Service> {
        Vec::new()
    }
    pub fn state(_name: &str) -> Option<State> {
        None
    }
    pub fn dependents(_name: &str) -> Result<Vec<String>, String> {
        Err(NONE.into())
    }
    pub fn stop(_name: &str, _wait: Duration) -> Result<(), String> {
        Err(NONE.into())
    }
    pub fn pause(_name: &str, _wait: Duration) -> Result<(), String> {
        Err(NONE.into())
    }
    pub fn resume(_name: &str, _wait: Duration) -> Result<(), String> {
        Err(NONE.into())
    }
    pub fn start(_name: &str, _wait: Duration) -> Result<(), String> {
        Err(NONE.into())
    }
    pub fn expand(s: &str) -> String {
        s.to_string()
    }
}

/// The services running, paused, or on their way (Windows; none elsewhere).
pub fn list() -> Vec<Service> {
    imp::list()
}

/// Where a service is now; None when it cannot be read.
pub fn state(name: &str) -> Option<State> {
    imp::state(name)
}

/// The services running that need `name`, in the order to stop them (those
/// that need them first).
pub fn dependents(name: &str) -> Result<Vec<String>, String> {
    imp::dependents(name)
}

/// Stops a service and waits up to `wait` for it to stop.
pub fn stop(name: &str, wait: Duration) -> Result<(), String> {
    imp::stop(name, wait)
}

/// Pauses a service (only those that take a pause) and waits for it.
pub fn pause(name: &str, wait: Duration) -> Result<(), String> {
    imp::pause(name, wait)
}

/// Lets a paused service run again and waits for it.
pub fn resume(name: &str, wait: Duration) -> Result<(), String> {
    imp::resume(name, wait)
}

/// Starts a service and waits for it to run.
pub fn start(name: &str, wait: Duration) -> Result<(), String> {
    imp::start(name, wait)
}

/// `%Variables%` expanded as Windows does (unchanged elsewhere).
pub fn expand(s: &str) -> String {
    imp::expand(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_of_a_command_line() {
        let env = |s: &str| s.replace("%SystemRoot%", r"C:\Windows");
        let p = |c: &str| program(c, &env).map(|p| p.display().to_string());
        assert_eq!(p(r#""C:\Program Files\Acme\svc.exe" -k run"#).as_deref(), Some(r"C:\Program Files\Acme\svc.exe"));
        assert_eq!(p(r"C:\Program Files\Acme\svc.EXE -service").as_deref(), Some(r"C:\Program Files\Acme\svc.EXE"));
        assert_eq!(p(r"%SystemRoot%\System32\svchost.exe -k netsvcs -p").as_deref(), Some(r"C:\Windows\System32\svchost.exe"));
        assert_eq!(p(r"\SystemRoot\System32\drivers\x.sys").as_deref(), Some(r"C:\Windows\System32\drivers\x.sys"));
        assert_eq!(p(r"\??\C:\Tools\a.exe").as_deref(), Some(r"C:\Tools\a.exe"));
        assert_eq!(p("   "), None);
    }

    /// The services of this PC are read (Windows always runs some).
    #[cfg(windows)]
    #[test]
    fn services_are_read() {
        let all = list();
        assert!(all.len() > 10, "{}", all.len());
        let rpc = all.iter().find(|s| s.name.eq_ignore_ascii_case("RpcSs")).expect("RpcSs");
        assert!(rpc.state == State::Running && rpc.pid != 0 && !rpc.command.is_empty(), "{rpc:?}");
        assert_eq!(state("RpcSs"), Some(State::Running));
        assert!(program(&rpc.command, &expand).is_some_and(|p| p.ends_with("svchost.exe")));
    }
}
