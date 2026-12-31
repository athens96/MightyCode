//! Child processes with redirected standard streams (C# `ChildProcess`, ChildProcess.cs): created suspended, put in a job object
//! that kills everything in it when its handle closes, and only then started, so neither the child nor anything it starts can
//! outlive the app; no window; UTF-8 through a hidden console of the app's own that every child inherits.

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::io;
use std::os::windows::io::{FromRawHandle, IntoRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use mighty_platform::{BoxFuture, Child, ChildControl, PlatformError, ProcessHost, Result, SpawnRequest};
use tokio::io::AsyncWrite;
use tokio::net::windows::named_pipe::NamedPipeServer;
use tokio::sync::watch;
use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, OPEN_EXISTING, PIPE_ACCESS_INBOUND, PIPE_ACCESS_OUTBOUND,
};
use windows_sys::Win32::Storage::FileSystem::{FILE_READ_ATTRIBUTES, FILE_WRITE_ATTRIBUTES};
use windows_sys::Win32::System::Console::{
    AllocConsole, GetConsoleWindow, GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetConsoleCP, SetConsoleOutputCP,
    SetStdHandle,
};
use windows_sys::Win32::System::JobObjects::TerminateJobObject;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::Pipes::{CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT};
use windows_sys::Win32::System::Threading::{
    CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT,
    GetExitCodeProcess, INFINITE, InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
    PROC_THREAD_ATTRIBUTE_JOB_LIST, PROCESS_INFORMATION, ResumeThread, STARTF_USESTDHANDLES, STARTUPINFOEXW, TerminateProcess,
    UpdateProcThreadAttribute, WaitForSingleObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindow};

use crate::Variables;
use crate::command::command_line;
use crate::win::{active_processes, check, ended, environment_block, job_processes, kill_on_close_job, last_error, owned, raw, wide};

/// Every launch runs alone (C# `WindowsLaunchGate`, ChildProcess.cs:11, 47): the console set-up and the moment the child's
/// inheritable pipe ends exist are never interleaved with another launch's.
static LAUNCH_GATE: Mutex<()> = Mutex::new(());
static CONSOLE_READY: AtomicBool = AtomicBool::new(false);

/// UTF-8, the code page the hidden console is set to before every launch (ChildProcess.cs:137).
const UTF8_CODE_PAGE: u32 = 65001;
/// `TerminateJobObject(job, 1)`: the exit code of a killed child (ChildProcess.cs:52).
pub const KILLED_EXIT_CODE: i32 = 1;
/// How long a close waits for the child, and then for its job to empty (ChildProcess.cs:60, 71).
const CLOSE_WAIT: Duration = Duration::from_secs(3);

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Starts children as C# `ChildProcess.Start` does on Windows. See [`mighty_platform::ProcessHost`] for the contract.
#[derive(Debug, Clone, Copy, Default)]
pub struct WindowsProcessHost;

impl WindowsProcessHost {
    pub fn new() -> WindowsProcessHost {
        WindowsProcessHost
    }
}

impl ProcessHost for WindowsProcessHost {
    fn spawn(&self, request: SpawnRequest) -> BoxFuture<'_, Result<Child>> {
        Box::pin(async move { start(&request, false) })
    }

    fn spawn_app_driver(&self, request: SpawnRequest) -> BoxFuture<'_, Result<Child>> {
        Box::pin(async move {
            if request.restricted.is_some()
                || request.shell_command.is_some()
                || request.devtools_pipe
                || request.process_limit.is_some()
                || request.program.file_name() != Some(std::ffi::OsStr::new("cua-driver.exe"))
                || request.args != ["mcp"]
            {
                return Err(PlatformError::Invalid("expected the local desktop driver".into()));
            }
            start(&request, true)
        })
    }

    /// The update helper's start and the relaunched app's (C# `Process.Start` with `UseShellExecute = false`, MainWindow.AppUpdate.cs:73-82,
    /// Program.cs:236-249): see [`start_detached`].
    fn start_detached(&self, request: mighty_platform::DetachedRequest) -> Result<u32> {
        start_detached(&request, false)
    }

    /// The relaunched app's start: [`start_detached`] staying in a job that lets no child break away.
    fn start_detached_or_in_job(&self, request: mighty_platform::DetachedRequest) -> Result<u32> {
        start_detached(&request, true)
    }

    /// C# `ProviderCatalog.StartCli` (ProviderCatalog.cs:117-126): a batch file (npm's `pi.cmd`) through cmd.exe with every argument
    /// quoted and the working folder never searched ([`crate::command::launch`]); anything else directly, as `ChildProcess.StartInfo`
    /// builds it (the caller's environment, then `NO_COLOR=1`).
    fn cli_request(&self, program: &Path, args: &[String], cwd: &Path, env: &BTreeMap<String, String>) -> Result<SpawnRequest> {
        let resolved = text(program);
        if crate::command::is_batch(&resolved) {
            return crate::command::launch(&resolved, args, cwd, Some(env), None);
        }
        let mut request = SpawnRequest::new(program, args.iter().cloned(), cwd);
        request.env.clear();
        for (name, value) in env {
            set_ignoring_case(&mut request.env, name, value);
        }
        set_ignoring_case(&mut request.env, "NO_COLOR", "1");
        Ok(request)
    }

    /// C# `RunManager.ExecuteAsync`'s shell kind (RunManager.cs:323, 389): `%ComSpec%` (else `C:\Windows\System32\cmd.exe`) run as
    /// `/d /s /c "<command>"`, the command as typed (the `shellCommand` of `ChildProcess.Start`).
    fn shell_request(&self, command: &str, cwd: &Path, env: &BTreeMap<String, String>) -> SpawnRequest {
        let interpreter = std::env::var_os("ComSpec").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows\System32\cmd.exe"));
        let mut request = SpawnRequest::new(interpreter, ["/d", "/s", "/c", command], cwd);
        request.env.clear();
        for (name, value) in env {
            set_ignoring_case(&mut request.env, name, value);
        }
        set_ignoring_case(&mut request.env, "NO_COLOR", "1");
        request.shell_command = Some(command.to_string());
        request
    }

    /// W9-E: the Ouroboros dashboard daemon's start (C# `OuroborosDashboardClient.Capture`: `Process.Start`, `WaitForExitAsync`,
    /// `Kill(entireProcessTree: false)`): see [`start_waitable`].
    fn start_detached_waitable(&self, request: mighty_platform::DetachedRequest) -> Result<Box<dyn mighty_platform::DetachedChild>> {
        start_waitable(&request)
    }
}

/// `dictionary[name] = value` on a dictionary that ignores case: an entry already there in another spelling takes the value.
fn set_ignoring_case(map: &mut BTreeMap<String, String>, name: &str, value: &str) {
    let key = map.keys().find(|key| crate::win::equal_ignore_case(key, name)).cloned().unwrap_or_else(|| name.to_string());
    map.insert(key, value.to_string());
}

/// Gives the app, once, a console of its own that every child inherits: cmd built-ins and native CLIs then write UTF-8 into the
/// pipes (C# `EnsureConsole`, ChildProcess.cs:112-120). Windows 11 24H2 can make a console that never has a window
/// (`AllocConsoleWithOptions`); before that one can only be made with its window and hidden at once. The app's own standard
/// handles are put back. A process that already has a console keeps it.
fn ensure_console() {
    if CONSOLE_READY.swap(true, Ordering::SeqCst) {
        return;
    }
    // SAFETY: plain Win32 calls on this process's console and standard handles.
    unsafe {
        if !GetConsoleWindow().is_null() {
            return;
        }
        let (input, output, error) = (GetStdHandle(STD_INPUT_HANDLE), GetStdHandle(STD_OUTPUT_HANDLE), GetStdHandle(STD_ERROR_HANDLE));
        if !windowless_console() {
            AllocConsole();
            ShowWindow(GetConsoleWindow(), SW_HIDE);
        }
        SetStdHandle(STD_INPUT_HANDLE, input);
        SetStdHandle(STD_OUTPUT_HANDLE, output);
        SetStdHandle(STD_ERROR_HANDLE, error);
    }
}

/// ALLOC_CONSOLE_OPTIONS (ChildProcess.cs:192): the mode (2 = a console session without a window), and the show command for a
/// window when one is made.
#[repr(C)]
struct AllocConsoleOptions {
    mode: i32,
    use_show_window: i32,
    show_window: u16,
}

/// A console with no window at all, or false where Windows has no such call (before build 26100) or it gave none
/// (ChildProcess.cs:123-131). Looked up at run time: an import of it would keep the app from loading on older Windows.
fn windowless_console() -> bool {
    const ALLOC_CONSOLE_MODE_NO_WINDOW: i32 = 2;
    const ALLOC_CONSOLE_RESULT_NO_CONSOLE: i32 = 0;
    type AllocConsoleWithOptions = unsafe extern "system" fn(*mut AllocConsoleOptions, *mut i32) -> i32;
    let kernel32 = wide("kernel32.dll");
    // SAFETY: kernel32 is always loaded; the name is NUL-terminated; the entry point has this signature where it exists.
    unsafe {
        let module = GetModuleHandleW(kernel32.as_ptr());
        if module.is_null() {
            return false;
        }
        let Some(entry) = GetProcAddress(module, c"AllocConsoleWithOptions".as_ptr().cast()) else { return false };
        let alloc: AllocConsoleWithOptions = std::mem::transmute(entry);
        let mut options = AllocConsoleOptions { mode: ALLOC_CONSOLE_MODE_NO_WINDOW, use_show_window: 0, show_window: 0 };
        let mut made = ALLOC_CONSOLE_RESULT_NO_CONSOLE;
        alloc(&mut options, &mut made) >= 0 && made != ALLOC_CONSOLE_RESULT_NO_CONSOLE
    }
}

/// One pipe between the app and a child: the app's end overlapped (for tokio) and not inheritable, the child's end synchronous and
/// inheritable, with the rights `CreatePipe` gives its two ends. C# uses `CreatePipe` (ChildProcess.cs:143-144), whose ends are
/// both synchronous; an anonymous pipe is a named pipe underneath, so the child sees the same handle either way.
struct Pipe {
    app: OwnedHandle,
    child: OwnedHandle,
}

fn random_hex_16() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|error| PlatformError::Refused(format!("random pipe name: {error}")))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn pipe(app_reads: bool) -> Result<Pipe> {
    let suffix = random_hex_16()?;
    let name = wide(format!(r"\\.\pipe\mighty-child-{}-{suffix}", std::process::id()));
    let access = if app_reads { PIPE_ACCESS_INBOUND } else { PIPE_ACCESS_OUTBOUND };
    let owner = crate::agent_io::token_owner()?;
    let descriptor = crate::agent_io::Descriptor::owner_only(&owner)?;
    let server_security = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.as_ptr(),
        bInheritHandle: 0,
    };
    // SAFETY: a NUL-terminated unpredictable name; one instance; owner-only SDDL security (the app's end is not inherited).
    let app = owned(unsafe {
        CreateNamedPipeW(
            name.as_ptr(),
            access | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            4096,
            4096,
            0,
            &server_security,
        )
    })?;
    let inherit = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: 1,
    };
    let rights = if app_reads { GENERIC_WRITE | FILE_READ_ATTRIBUTES } else { GENERIC_READ | FILE_WRITE_ATTRIBUTES };
    // SAFETY: the pipe just made, opened once by its name with inheritable security.
    let child = owned(unsafe { CreateFileW(name.as_ptr(), rights, 0, &inherit, OPEN_EXISTING, 0, std::ptr::null_mut()) })?;
    Ok(Pipe { app, child })
}

/// The app's end of a pipe as a tokio stream (it must run inside a tokio runtime with I/O enabled).
fn async_pipe(handle: OwnedHandle) -> Result<NamedPipeServer> {
    // SAFETY: an overlapped named-pipe server handle this function owns alone.
    Ok(unsafe { NamedPipeServer::from_raw_handle(handle.into_raw_handle()) }?)
}

/// `PROC_THREAD_ATTRIBUTE_LIST` storage, deleted on drop.
pub(crate) struct AttributeList {
    buffer: Vec<u64>,
}

impl AttributeList {
    pub(crate) fn new(count: u32) -> Result<AttributeList> {
        let mut bytes = 0usize;
        // SAFETY: the documented size query (it fails with ERROR_INSUFFICIENT_BUFFER and sets `bytes`).
        unsafe { InitializeProcThreadAttributeList(std::ptr::null_mut(), count, 0, &mut bytes) };
        let mut list = AttributeList { buffer: vec![0u64; bytes.div_ceil(8).max(1)] };
        // SAFETY: a buffer of at least `bytes` bytes, 8-byte aligned.
        check(unsafe { InitializeProcThreadAttributeList(list.as_ptr(), count, 0, &mut bytes) }).inspect_err(|_| list.buffer.clear())?;
        Ok(list)
    }

    pub(crate) fn as_ptr(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.buffer.as_mut_ptr().cast()
    }

    /// # Safety
    /// `value` must stay valid until the list's last use (CreateProcessW reads it then).
    pub(crate) unsafe fn set(&mut self, attribute: u32, value: *const c_void, size: usize) -> Result<()> {
        // SAFETY: an initialized list; the caller keeps `value` alive.
        check(unsafe {
            UpdateProcThreadAttribute(self.as_ptr(), 0, attribute as usize, value, size, std::ptr::null_mut(), std::ptr::null())
        })
    }
}

impl Drop for AttributeList {
    fn drop(&mut self) {
        if !self.buffer.is_empty() {
            // SAFETY: a list InitializeProcThreadAttributeList initialized.
            unsafe { DeleteProcThreadAttributeList(self.as_ptr()) };
        }
    }
}

pub(crate) type ExitWatch = watch::Receiver<Option<std::result::Result<i32, i32>>>;

/// Waits on a thread of its own for the process to end and publishes its exit code (C# `Completion`, ChildProcess.cs:29-33):
/// `Ok(code)`, or `Err(win32 error)` when Windows could not say. The thread owns the process handle and closes it after.
pub(crate) fn watch_exit(process: OwnedHandle, name: &str) -> io::Result<(ExitWatch, std::thread::JoinHandle<()>)> {
    let (sender, receiver) = watch::channel(None);
    // The default stack: 64 KiB overflowed in debug builds as the exit wakes its waiters (Windows only commits what is touched).
    let thread = std::thread::Builder::new().name(name.to_string()).spawn(move || {
        // SAFETY: a process handle this thread owns.
        let result = unsafe {
            let mut code = 0u32;
            if WaitForSingleObject(raw(&process), INFINITE) == WAIT_OBJECT_0 && GetExitCodeProcess(raw(&process), &mut code) != 0 {
                Ok(code as i32)
            } else {
                Err(io::Error::last_os_error().raw_os_error().unwrap_or(-1))
            }
        };
        sender.send_replace(Some(result));
        drop(process);
    })?;
    Ok((receiver, thread))
}

/// The exit code once `exit` has one.
pub(crate) async fn exited(exit: &ExitWatch) -> Result<i32> {
    let mut exit = exit.clone();
    loop {
        let current = *exit.borrow_and_update();
        if let Some(result) = current {
            return result.map_err(|code| PlatformError::Io(io::Error::from_raw_os_error(code)));
        }
        if exit.changed().await.is_err() {
            return Err(PlatformError::Io(io::Error::other("the process's wait ended without its exit code")));
        }
    }
}

fn validate(request: &SpawnRequest) -> Result<()> {
    if !request.program.is_absolute() || !request.cwd.is_absolute() {
        return Err(PlatformError::Invalid("the program and the working folder need absolute paths".into()));
    }
    // cmd.exe would take the first place of the limit, and the program it is to run would not start.
    if request.process_limit.is_some_and(|processes| processes == 0 || request.shell_command.is_some()) {
        return Err(PlatformError::Invalid("a process limit needs a program started directly".into()));
    }
    let nul = |text: &str| text.contains('\0');
    if request.args.iter().any(|argument| nul(argument)) || request.shell_command.as_deref().is_some_and(nul) {
        return Err(PlatformError::Invalid("an argument holds a NUL".into()));
    }
    // A name may begin with `=` (the hidden `=C:` drive folders std's `env::vars` lists); C# lays any name over the block.
    if request.env.iter().any(|(name, value)| name.is_empty() || name.chars().skip(1).any(|c| c == '=') || nul(name) || nul(value)) {
        return Err(PlatformError::Invalid("invalid child environment".into()));
    }
    if request.env_remove.iter().any(|name| name.is_empty() || name.chars().skip(1).any(|c| c == '=') || nul(name)) {
        return Err(PlatformError::Invalid("invalid child environment".into()));
    }
    Ok(())
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// A process that outlives the app (the port's `start_detached`; C# `Process.Start` with `UseShellExecute = false`), started by
/// [`create_detached`]; both handles are closed at once and the answer is the process id. When this process sits in a job that does not
/// let a child break away, it fails (`Refused`) rather than start a process that job would end — unless `stay_in_job`, when it starts
/// the child in that job without breaking away (C#'s `Process.Start`).
fn start_detached(request: &mighty_platform::DetachedRequest, stay_in_job: bool) -> Result<u32> {
    let (process, id) = create_detached(request, stay_in_job)?;
    drop(process);
    Ok(id)
}

/// The one `CreateProcessW` of every detached start ([`start_detached`], [`start_waitable`]): no handle inherited (`bInheritHandles =
/// FALSE`, no standard handles given), `CREATE_UNICODE_ENVIRONMENT | CREATE_BREAKAWAY_FROM_JOB`, plus `CREATE_NO_WINDOW` when hidden
/// (C#'s `CreateNoWindow`); never `CREATE_NEW_PROCESS_GROUP`, which sets the child's "ignore Ctrl+C" (its `ConsoleFlags` bit 0) for it
/// and every process it starts — after an update the app's terminal panes would no longer stop on Ctrl+C (C#'s `Process.Start` passes
/// no group flag either); the environment exactly as given (names compared ignoring case, the block sorted as C#'s) or this process's
/// own; the working folder given. It joins no job of the app's. When this process sits in a job that lets no child break away, the start
/// is refused (`Refused`), or with `stay_in_job` made again in that job without breaking away. The thread handle is closed at once; the
/// process handle and id are the answer.
fn create_detached(request: &mighty_platform::DetachedRequest, stay_in_job: bool) -> Result<(OwnedHandle, u32)> {
    use mighty_platform::DetachedEnvironment;
    use windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED;
    use windows_sys::Win32::System::JobObjects::IsProcessInJob;
    use windows_sys::Win32::System::Threading::{CREATE_BREAKAWAY_FROM_JOB, CREATE_NO_WINDOW, GetCurrentProcess, STARTUPINFOW};

    if !request.program.is_absolute() || !request.cwd.is_absolute() {
        return Err(PlatformError::Invalid("the program and the working folder need absolute paths".into()));
    }
    if request.args.iter().any(|argument| argument.contains('\0')) {
        return Err(PlatformError::Invalid("an argument holds a NUL".into()));
    }
    let environment = match &request.environment {
        DetachedEnvironment::Inherit => None,
        DetachedEnvironment::Exactly(values) => {
            let invalid = |name: &str, value: &str| {
                name.is_empty() || name.chars().skip(1).any(|c| c == '=') || name.contains('\0') || value.contains('\0')
            };
            if values.iter().any(|(name, value)| invalid(name, value)) {
                return Err(PlatformError::Invalid("invalid child environment".into()));
            }
            Some(environment_block(Variables::from(values).iter()))
        }
    };
    let mut command = wide(command_line(&text(&request.program), &request.args, None));
    let (application, directory) = (wide(&request.program), wide(&request.cwd));
    let mut flags = CREATE_UNICODE_ENVIRONMENT;
    if request.hidden {
        flags |= CREATE_NO_WINDOW;
    }
    let block = environment.as_ref().map_or(std::ptr::null(), |block| block.as_ptr().cast::<c_void>());
    let create = |flags: u32, command: &mut Vec<u16>| -> std::result::Result<(OwnedHandle, u32), io::Error> {
        // SAFETY: a zeroed plain-data struct; only its size is set (no standard handles, no window settings).
        let mut startup: STARTUPINFOW = unsafe { std::mem::zeroed() };
        startup.cb = size_of::<STARTUPINFOW>() as u32;
        // SAFETY: a zeroed plain-data struct CreateProcessW fills.
        let mut started: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: NUL-terminated strings, a mutable command line, a double-NUL UTF-16 environment block or null (this process's own),
        // a valid startup struct; nothing is inherited.
        let ok = unsafe {
            CreateProcessW(
                application.as_ptr(),
                command.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                flags,
                block,
                directory.as_ptr(),
                &startup,
                &mut started,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the two handles CreateProcessW just returned, owned here; the thread's is closed at once.
        let (process, thread) = unsafe { (OwnedHandle::from_raw_handle(started.hProcess), OwnedHandle::from_raw_handle(started.hThread)) };
        drop(thread);
        Ok((process, started.dwProcessId))
    };
    match create(flags | CREATE_BREAKAWAY_FROM_JOB, &mut command) {
        Ok(started) => Ok(started),
        Err(error) => {
            let mut in_job = 0;
            // SAFETY: this process's pseudo handle; a null job asks about any job.
            let jobbed = unsafe { IsProcessInJob(GetCurrentProcess(), std::ptr::null_mut(), &mut in_job) } != 0 && in_job != 0;
            if error.raw_os_error() != Some(ERROR_ACCESS_DENIED as i32) || !jobbed {
                return Err(PlatformError::Io(error));
            }
            if !stay_in_job {
                return Err(PlatformError::Refused("this process's job does not let a process break away from it".into()));
            }
            create(flags, &mut command).map_err(PlatformError::Io)
        }
    }
}

/// C# `ChildProcess.StartWindows` (ChildProcess.cs:133-167).
fn start(request: &SpawnRequest, app_driver: bool) -> Result<Child> {
    validate(request)?;
    let _gate = lock(&LAUNCH_GATE);
    // A hidden inherited console gives cmd built-ins and native CLIs UTF-8 pipes.
    ensure_console();
    // SAFETY: plain calls on the app's console.
    unsafe {
        SetConsoleCP(UTF8_CODE_PAGE);
        SetConsoleOutputCP(UTF8_CODE_PAGE);
    }
    let (stdin, stdout, stderr) = (pipe(false)?, pipe(true)?, pipe(true)?);
    // The app's ends join the runtime's I/O before the job or the child exist: a launch that fails (or panics, outside a runtime
    // with I/O) here leaves no child to end and no job handle to close. Past this point every failure closes the job as it returns
    // (C#'s `finally`, ChildProcess.cs:165).
    let (input, output, error) = match (async_pipe(stdin.app), async_pipe(stdout.app), async_pipe(stderr.app)) {
        (Ok(input), Ok(output), Ok(error)) => (input, output, error),
        (input, output, error) => {
            let failure = [input.err(), output.err(), error.err()].into_iter().flatten().next();
            return Err(failure.unwrap_or_else(|| PlatformError::Io(io::Error::other("pipe"))));
        }
    };
    let job = match request.process_limit {
        _ if app_driver => crate::win::driver_job()?,
        Some(processes) => crate::win::limited_job(processes)?,
        None => kill_on_close_job()?,
    };
    // MC-42: a sandboxed run's token (made before anything starts: no token, no run) and its job's UI limits.
    let token = match &request.restricted {
        Some(restricted) => {
            crate::sandbox::limit_ui(raw(&job))?;
            Some(crate::sandbox::restricted_token(&restricted.restricting_sids)?)
        }
        None => None,
    };

    // MC-241: the DevTools pair for `--remote-debugging-pipe`: the browser reads the first handle and writes the second, which its
    // `--remote-debugging-io-pipes=<read>,<write>` names (the handle values are the same in the child: they are inherited, not copied).
    let devtools = if request.devtools_pipe { Some((pipe(false)?, pipe(true)?)) } else { None };
    let devtools_args: Vec<String> = devtools
        .iter()
        .map(|(commands, answers)| {
            format!("--remote-debugging-io-pipes={},{}", raw(&commands.child) as usize, raw(&answers.child) as usize)
        })
        .collect();
    let devtools_ends = match devtools {
        Some((commands, answers)) => {
            let (writer, reader) = (async_pipe(commands.app)?, async_pipe(answers.app)?);
            Some((writer, reader, commands.child, answers.child))
        }
        None => None,
    };
    let program = text(&request.program);
    let mut all_args = request.args.clone();
    all_args.extend(devtools_args);
    let mut command = wide(command_line(&program, &all_args, request.shell_command.as_deref()));
    // `ProcessStartInfo.Environment`: this process's environment without the names the request takes out, then the request's laid
    // over it, names ignoring case.
    let mut variables = Variables::process();
    for name in &request.env_remove {
        variables.remove(name);
    }
    for (name, value) in &request.env {
        variables.set(name.clone(), value.clone());
    }
    let environment = environment_block(variables.iter());
    let (application, directory) = (wide(&request.program), wide(&request.cwd));

    // Only the three pipe ends are inherited, whatever else of the app is inheritable at this moment: C# passes
    // bInheritHandles = TRUE with its launch gate alone (ChildProcess.cs:152), which cannot stop another thread's inheritable
    // handle (a std::process::Command spawn) leaking in. The list keeps the port's contract; the creation flags are C#'s plus
    // EXTENDED_STARTUPINFO_PRESENT, which only says the list is there.
    let mut inherited: Vec<HANDLE> = vec![raw(&stdin.child), raw(&stdout.child), raw(&stderr.child)];
    if let Some((_, _, commands, answers)) = &devtools_ends {
        inherited.extend([raw(commands), raw(answers)]);
    }
    let mut attributes = AttributeList::new(2)?;
    // SAFETY: `inherited` outlives CreateProcessW below.
    unsafe { attributes.set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, inherited.as_ptr().cast(), size_of_val(inherited.as_slice()))? };
    // The child is in the job from its creation (C# assigns it after CreateProcess, ChildProcess.cs:153): an app that ends between
    // the two would leave a suspended child in no job, which nothing ever ends (a `git status` outlived the smoke that way).
    let jobs: [HANDLE; 1] = [raw(&job)];
    // SAFETY: `jobs` and the job outlive CreateProcessW below.
    unsafe { attributes.set(PROC_THREAD_ATTRIBUTE_JOB_LIST, jobs.as_ptr().cast(), size_of_val(&jobs))? };
    // SAFETY: a zeroed plain-data struct, filled below.
    let mut startup: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.StartupInfo.hStdInput = inherited[0];
    startup.StartupInfo.hStdOutput = inherited[1];
    startup.StartupInfo.hStdError = inherited[2];
    startup.lpAttributeList = attributes.as_ptr();
    // SAFETY: a zeroed plain-data struct CreateProcessW fills.
    let mut child: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    let flags = CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT;
    match &token {
        // MC-42: a restricted copy of this process's own primary token needs no privilege to start a process with.
        // SAFETY: as below, plus a primary token handle this launch owns.
        Some(token) => check(unsafe {
            windows_sys::Win32::System::Threading::CreateProcessAsUserW(
                raw(token),
                application.as_ptr(),
                command.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
                flags,
                environment.as_ptr().cast(),
                directory.as_ptr(),
                &startup.StartupInfo,
                &mut child,
            )
        })?,
        // SAFETY: NUL-terminated strings, a mutable command line, a double-NUL UTF-16 environment block, a valid startup struct.
        None => check(unsafe {
            CreateProcessW(
                application.as_ptr(),
                command.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
                flags,
                environment.as_ptr().cast(),
                directory.as_ptr(),
                &startup.StartupInfo,
                &mut child,
            )
        })?,
    }
    drop(token);
    // SAFETY: the handles CreateProcessW just returned, owned here.
    let (process, thread) = unsafe { (OwnedHandle::from_raw_handle(child.hProcess), OwnedHandle::from_raw_handle(child.hThread)) };
    // Already in the job (the attribute above). Only a desktop driver opens separate user apps.
    // SAFETY: valid process and thread handles.
    let started = unsafe { ResumeThread(raw(&thread)) != u32::MAX };
    if !started {
        let error = last_error();
        // SAFETY: the suspended child this launch made.
        unsafe { TerminateProcess(raw(&process), 1) };
        return Err(error);
    }
    drop(thread);
    drop((stdin.child, stdout.child, stderr.child));
    let devtools = devtools_ends.map(|(writer, reader, commands, answers)| {
        drop((commands, answers));
        (writer, reader)
    });
    drop(attributes);
    drop(_gate);

    let exit = match watch_exit(process, "mighty-child-wait") {
        Ok((exit, _detached)) => exit,
        Err(error) => {
            // SAFETY: the job this launch made; its child cannot be waited for, so it ends now.
            unsafe { TerminateJobObject(raw(&job), 1) };
            return Err(error.into());
        }
    };
    let control = Arc::new(WindowsChild {
        job: Mutex::new(Some(job)),
        exit,
        members: Mutex::new(Vec::new()),
        killed: AtomicBool::new(false),
        closed: tokio::sync::Mutex::new(false),
    });
    let mut started = Child::new(child.dwProcessId, Box::new(ClosingWriter(Some(input))), Box::new(output), Box::new(error), control);
    if let Some((writer, reader)) = devtools {
        started.devtools = Some((Box::new(reader), Box::new(writer)));
    }
    Ok(started)
}

/// The child's stdin: `shutdown` closes it (C# `Input.Close()`), so the child reads its end; a named pipe's own shutdown does
/// nothing. A write in flight still reaches the child first.
struct ClosingWriter(Option<NamedPipeServer>);

impl AsyncWrite for ClosingWriter {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, bytes: &[u8]) -> Poll<io::Result<usize>> {
        match self.0.as_mut() {
            Some(pipe) => Pin::new(pipe).poll_write(cx, bytes),
            None => Poll::Ready(Err(io::ErrorKind::BrokenPipe.into())),
        }
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.0.as_mut() {
            Some(pipe) => Pin::new(pipe).poll_flush(cx),
            None => Poll::Ready(Ok(())),
        }
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        if let Some(pipe) = self.0.as_mut() {
            std::task::ready!(Pin::new(pipe).poll_flush(cx))?;
        }
        self.0 = None;
        Poll::Ready(Ok(()))
    }
}

/// One child's job and exit (C# `ChildProcess` without its streams, which [`Child`] holds).
pub(crate) struct WindowsChild {
    /// None once a close has begun and ended, finished or dropped half-way.
    job: Mutex<Option<OwnedHandle>>,
    exit: ExitWatch,
    /// The job's processes at the first kill, until a close has seen each of them end.
    members: Mutex<Vec<OwnedHandle>>,
    killed: AtomicBool,
    /// Held by the close that runs, so closes run one at a time; true once one has finished (C# `disposed`).
    closed: tokio::sync::Mutex<bool>,
}

/// Closes the job's handle when the close holding it ends, however it ends: a close dropped half-way (a cancelled task) still ends
/// everything left in the job, as C#'s `finally` does (ChildProcess.cs:81).
struct CloseJob<'a>(&'a Mutex<Option<OwnedHandle>>);

impl Drop for CloseJob<'_> {
    fn drop(&mut self) {
        drop(lock(self.0).take());
    }
}

impl ChildControl for WindowsChild {
    /// `TerminateJobObject(job, 1)` (ChildProcess.cs:50-53): the child and everything it started, at once. The first kill also
    /// keeps a handle to each process the job held, for the close to wait on.
    fn kill(&self) {
        if let Some(job) = lock(&self.job).as_ref() {
            if !self.killed.swap(true, Ordering::SeqCst) {
                *lock(&self.members) = job_processes(raw(job));
            }
            // SAFETY: a job handle this control owns.
            unsafe { TerminateJobObject(raw(job), KILLED_EXIT_CODE as u32) };
        }
    }

    fn wait(&self) -> BoxFuture<'_, Result<i32>> {
        Box::pin(exited(&self.exit))
    }

    /// C# `DisposeAsync` (ChildProcess.cs:54-85): kill; wait up to 3 s for the exit; then, since `TerminateJobObject` is
    /// asynchronous and the parent can already have exited while a descendant still owns the workspace's files, wait up to 3 s
    /// more until the job holds no process; finally close the job (which ends anything left). A close waits for one already
    /// running; a second close after one that finished does nothing. A close dropped half-way has still closed the job, and the
    /// next close waits for the exit and the job's processes again and finishes.
    ///
    /// Beyond C#: the job's count of active processes drops before a terminated process has finished ending (seen here at 0
    /// within 0.1 ms of the kill while a `start /b` descendant still ran for some milliseconds; C#'s check passes only because
    /// `Process.GetProcessById` is slower than that). So the processes the job holds at the kill are also waited for, each until
    /// it has ended, within the same 3 s — what C#'s "job disposal returned while its descendant was alive" check asks.
    fn close(&self) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            let mut closed = self.closed.lock().await;
            if *closed {
                return Ok(());
            }
            let job = CloseJob(&self.job);
            self.kill();
            let outcome = async {
                match tokio::time::timeout(CLOSE_WAIT, exited(&self.exit)).await {
                    Ok(result) => result?,
                    Err(_) => return Err(PlatformError::TimedOut("the child to exit")),
                };
                let started = Instant::now();
                loop {
                    let active = lock(&self.job).as_ref().map(|job| active_processes(raw(job))).transpose()?.unwrap_or(0);
                    if active == 0 && lock(&self.members).iter().all(ended) {
                        return Ok(());
                    }
                    if started.elapsed() >= CLOSE_WAIT {
                        return Err(PlatformError::TimedOut("the child's descendants to close"));
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            }
            .await;
            drop(job);
            lock(&self.members).clear();
            *closed = true;
            outcome
        })
    }
}

/// Dropping a child that was never closed does not end it (the port's contract): its job handle stays open until the app exits,
/// as C#'s does when nothing disposes the child, and then Windows ends the job's processes.
impl Drop for WindowsChild {
    fn drop(&mut self) {
        if let Some(job) = lock(&self.job).take() {
            let _ = job.into_raw_handle();
        }
    }
}

/// Ends `control`'s child and releases it when a task that owned it is dropped half-way (C#'s `await using` on a cancelled
/// token): the kill is immediate; the close, which waits, runs on the runtime.
pub(crate) struct CloseOnDrop(pub(crate) Option<Arc<dyn ChildControl>>);

impl CloseOnDrop {
    pub(crate) fn disarm(mut self) -> Arc<dyn ChildControl> {
        self.0.take().expect("armed")
    }
}

impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        if let Some(control) = self.0.take() {
            control.kill();
            if let Ok(runtime) = tokio::runtime::Handle::try_current() {
                runtime.spawn(async move {
                    let _ = control.close().await;
                });
            }
        }
    }
}

/// A process that outlives the app, still waited for (the port's `start_detached_waitable`; C# `Process.Start` with
/// `UseShellExecute = false`), started by [`create_detached`]: it joins no job of the app's; when this process sits in a job that lets
/// no child break away, the child starts in that job (C#'s `Process.Start` never breaks away). The process handle is kept, to wait on
/// and to end this one process.
fn start_waitable(request: &mighty_platform::DetachedRequest) -> Result<Box<dyn mighty_platform::DetachedChild>> {
    let (process, id) = create_detached(request, true)?;
    let waited = process.try_clone().map_err(PlatformError::Io)?;
    let (exit, _thread) = watch_exit(waited, "detached-exit").map_err(PlatformError::Io)?;
    Ok(Box::new(WaitableChild { id, process, exit }))
}

/// A waitable detached process: its handle (to end it alone) and its exit code, read on a thread of its own.
struct WaitableChild {
    id: u32,
    process: OwnedHandle,
    exit: ExitWatch,
}

impl mighty_platform::DetachedChild for WaitableChild {
    fn id(&self) -> u32 {
        self.id
    }

    fn wait(&self) -> BoxFuture<'_, Result<i32>> {
        Box::pin(exited(&self.exit))
    }

    /// `TerminateProcess` on this process alone (C#'s `Kill(entireProcessTree: false)`): what it started keeps running.
    fn terminate(&self) {
        if self.exit.borrow().is_none() {
            // SAFETY: a process handle this child owns.
            unsafe { TerminateProcess(raw(&self.process), KILLED_EXIT_CODE as u32) };
        }
    }
}
