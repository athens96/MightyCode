//! Child processes with redirected standard streams (C# `ChildProcess`, Swift `NativeChildProcess` / `ProcessCapture`).

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::{BoxFuture, PlatformError, Result};

pub type ChildReader = Box<dyn AsyncRead + Send + Unpin>;
pub type ChildWriter = Box<dyn AsyncWrite + Send + Unpin>;

/// What to start. The program is a full path: finding a bare name on `PATH` (and `PATHEXT`) is the caller's, as the CLI locators do.
#[derive(Clone)]
pub struct SpawnRequest {
    pub program: PathBuf,
    pub args: Vec<String>,
    /// An existing absolute folder.
    pub cwd: PathBuf,
    /// Laid over this process's environment, name by name (Windows compares names ignoring case). An empty value stays set and
    /// empty: that is how a credential a fresh shell profile dropped is kept from being inherited (C# `WindowsShellEnvironment.Merge`).
    pub env: BTreeMap<String, String>,
    /// Names taken out of this process's environment before `env` is laid over it (Windows compares names ignoring case): the
    /// child's environment holds none of them unless `env` sets one again (C# `ProcessStartInfo.Environment.Remove`, as
    /// `WorkspaceGitInfo.Command` clears the app's `GIT_*` variables).
    pub env_remove: Vec<String>,
    /// Windows only: run `program` (cmd.exe) as `cmd.exe /d /s /c "<command>"` — how a `.cmd`/`.bat` shim starts. Elsewhere the
    /// spawn answers `Invalid`.
    pub shell_command: Option<String>,
    /// MC-42, Windows only: start the child with a restricted copy of this process's token (the agent sandbox). A host that cannot
    /// make one refuses the spawn (`Invalid`) rather than start it unrestricted; such a request is never handed to the daemon.
    pub restricted: Option<RestrictedLaunch>,
    /// MC-241: give the child a private pipe pair for the Chrome DevTools Protocol, as `--remote-debugging-pipe` reads it: the
    /// browser reads from fd 3 and writes to fd 4 on the Mac; on Windows the two inheritable handles are named by an added
    /// `--remote-debugging-io-pipes=<read>,<write>` argument. The app's ends are [`Child::devtools`]. No port is ever opened.
    pub devtools_pipe: bool,
    /// MC-600, Windows only: how many processes the child's job may hold at once, itself included: a program it starts past that
    /// never runs. A host that cannot hold the child to it refuses the spawn (`Invalid`); such a request is never handed to the daemon.
    pub process_limit: Option<u32>,
}

/// MC-42: the token a sandboxed run starts with on Windows: this process's own, write-restricted to `restricting_sids` (plus the
/// logon session's SID, which the host adds), every privilege but traverse removed, at low integrity, in a job with UI limits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestrictedLaunch {
    /// SDDL SIDs (`S-1-…`) a write must also be granted to.
    pub restricting_sids: Vec<String>,
}

impl SpawnRequest {
    /// A request as C# `ChildProcess.StartInfo` builds one: `NO_COLOR=1` set, nothing else changed.
    pub fn new(program: impl Into<PathBuf>, args: impl IntoIterator<Item = impl Into<String>>, cwd: impl Into<PathBuf>) -> SpawnRequest {
        let mut env = BTreeMap::new();
        env.insert("NO_COLOR".to_string(), "1".to_string());
        SpawnRequest {
            program: program.into(),
            args: args.into_iter().map(Into::into).collect(),
            cwd: cwd.into(),
            env,
            env_remove: Vec::new(),
            shell_command: None,
            restricted: None,
            devtools_pipe: false,
            process_limit: None,
        }
    }

    pub fn env(mut self, name: impl Into<String>, value: impl Into<String>) -> SpawnRequest {
        self.env.insert(name.into(), value.into());
        self
    }

    /// Takes `name` out of the environment the child inherits ([`SpawnRequest::env_remove`]).
    pub fn without(mut self, name: impl Into<String>) -> SpawnRequest {
        self.env_remove.push(name.into());
        self
    }
}

/// The environment's names only: values can be credentials.
impl fmt::Debug for SpawnRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SpawnRequest")
            .field("program", &self.program)
            .field("args", &self.args.len())
            .field("cwd", &self.cwd)
            .field("env", &self.env.keys().collect::<Vec<_>>())
            .field("env_remove", &self.env_remove)
            .field("shell_command", &self.shell_command.is_some())
            .field("restricted", &self.restricted.is_some())
            .field("devtools_pipe", &self.devtools_pipe)
            .field("process_limit", &self.process_limit)
            .finish()
    }
}

/// A process that outlives the app (W9: the update helper, the app relaunched after an update; [`ProcessHost::start_detached`]).
#[derive(Clone, PartialEq, Eq)]
pub struct DetachedRequest {
    /// A full path.
    pub program: PathBuf,
    pub args: Vec<String>,
    /// An existing absolute folder (the helper's: the app's `%TEMP%`; the relaunched app's: its own folder).
    pub cwd: PathBuf,
    pub environment: DetachedEnvironment,
    /// No window (Windows: `CREATE_NO_WINDOW`), as the helper starts.
    pub hidden: bool,
}

/// The detached process's whole environment.
#[derive(Clone, PartialEq, Eq)]
pub enum DetachedEnvironment {
    /// This process's own, as it is.
    Inherit,
    /// Exactly these variables and nothing else (the helper's `SystemRoot=C:\Windows`; the relaunched app's fresh user environment).
    Exactly(BTreeMap<String, String>),
}

/// The environment's names only: values can be credentials.
impl fmt::Debug for DetachedRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let environment: Option<Vec<&String>> = match &self.environment {
            DetachedEnvironment::Inherit => None,
            DetachedEnvironment::Exactly(values) => Some(values.keys().collect()),
        };
        f.debug_struct("DetachedRequest")
            .field("program", &self.program)
            .field("args", &self.args.len())
            .field("cwd", &self.cwd)
            .field("environment", &environment)
            .field("hidden", &self.hidden)
            .finish()
    }
}

/// A started child: its three pipes (each taken once) and its control. Dropping the pipes closes them; dropping the child does not
/// end it — call [`Child::close`].
pub struct Child {
    pub id: u32,
    pub stdin: Option<ChildWriter>,
    pub stdout: Option<ChildReader>,
    pub stderr: Option<ChildReader>,
    /// MC-241: the app's ends of the DevTools pipe pair of a [`SpawnRequest::devtools_pipe`] start: (read what the browser writes,
    /// write what the browser reads). Messages are JSON texts each ended by a NUL byte.
    pub devtools: Option<(ChildReader, ChildWriter)>,
    control: Arc<dyn ChildControl>,
}

impl Child {
    pub fn new(id: u32, stdin: ChildWriter, stdout: ChildReader, stderr: ChildReader, control: Arc<dyn ChildControl>) -> Child {
        Child { id, stdin: Some(stdin), stdout: Some(stdout), stderr: Some(stderr), devtools: None, control }
    }

    /// The control alone, for a task that kills or waits while another reads the pipes.
    pub fn control(&self) -> Arc<dyn ChildControl> {
        self.control.clone()
    }

    pub fn kill(&self) {
        self.control.kill();
    }

    pub async fn wait(&self) -> Result<i32> {
        self.control.wait().await
    }

    /// Closes the pipes, then [`ChildControl::close`].
    pub async fn close(self) -> Result<()> {
        let Child { control, .. } = self;
        control.close().await
    }
}

impl fmt::Debug for Child {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Child").field("id", &self.id).finish_non_exhaustive()
    }
}

/// Ending and waiting for one child.
pub trait ChildControl: Send + Sync {
    /// Ends the child **and everything it started**, at once and without asking (Windows: `TerminateJobObject`; the Mac: `SIGKILL`
    /// to its process group). Calling it again, or after the exit, does nothing.
    fn kill(&self);
    /// The exit code, once the child has exited (Windows: the DWORD as a signed number, as C# reads it).
    fn wait(&self) -> BoxFuture<'_, Result<i32>>;
    /// `kill`, then waits up to 3 s for the exit and, on Windows, up to 3 s more until the job holds no process, so no descendant
    /// still has the workspace's files open (C# `ChildProcess.DisposeAsync`). `TimedOut` when descendants remain.
    fn close(&self) -> BoxFuture<'_, Result<()>>;
    /// MC-38: the app let go of this child while it runs on (the background daemon keeps it for a later app to take up). Only a
    /// daemon's child is ever let go of.
    fn let_go(&self) -> bool {
        false
    }
    /// MC-38: what a later app needs to take this child up where this app stopped (a run's protocol state, as JSON text), left by the
    /// run engine once it has read the child's output to its end after [`ChildControl::let_go`]. A child that cannot be let go of
    /// ignores it.
    fn leave(&self, state: String) {
        let _ = state;
    }
}

/// A detached process the app waits on ([`ProcessHost::start_detached_waitable`]): it outlives the app, but the app can still read its
/// exit code and end it.
pub trait DetachedChild: Send + Sync {
    fn id(&self) -> u32;
    /// The exit code, once the process has exited (Windows: the DWORD as a signed number, as C# reads it).
    fn wait(&self) -> BoxFuture<'_, Result<i32>>;
    /// Ends this process only, never what it started (C#'s `Kill(entireProcessTree: false)`). Calling it again, or after the exit,
    /// does nothing.
    fn terminate(&self);
}

/// Starts child processes.
///
/// Contract:
/// - stdin, stdout and stderr are always pipes; text is UTF-8 both ways (Windows: the app keeps one hidden console of its own,
///   code page 65001, that children inherit, so cmd built-ins and native CLIs write UTF-8 into the pipes).
/// - No console window ever shows (Windows: `CREATE_NO_WINDOW` semantics).
/// - The child can never outlive the app: on Windows it is created suspended, joins a job object with
///   `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` and only then runs its first instruction, so everything it starts is in the job too and
///   dies when the app's job handle closes — at [`ChildControl::close`], or when the app exits or crashes. On the Mac the child leads
///   a new process group that `kill` signals whole.
/// - Only the given pipes are inherited (no other handle of the app leaks into the child).
/// - `env_remove` names are gone from the child's environment before `env` is laid over it.
pub trait ProcessHost: Send + Sync {
    fn spawn(&self, request: SpawnRequest) -> BoxFuture<'_, Result<Child>>;

    /// MC-375: a local desktop driver owns its stdio, not the apps a person opens through it.
    /// macOS opens those apps via Launch Services. Windows keeps the driver in its own job.
    /// Never used for agent processes, shell commands, or remote sessions.
    fn spawn_app_driver(&self, request: SpawnRequest) -> BoxFuture<'_, Result<Child>> {
        self.spawn(request)
    }

    /// MC-3: an agent run's child, `key` naming what it belongs to (its pane). Where the person keeps work running after the app
    /// closes, the app's process host hands this one to the background daemon, which owns the child and keeps its output; every other
    /// host, and the app's while that setting is off, starts it as [`ProcessHost::spawn`] does.
    fn spawn_keyed(&self, request: SpawnRequest, key: &str) -> BoxFuture<'_, Result<Child>> {
        let _ = key;
        self.spawn(request)
    }

    /// MC-38: the child of `key` an earlier app left running in the background daemon, attached where that app stopped reading
    /// (never started again); None when this host holds none for `key` (every host but the app's, and the app's without a daemon).
    fn attach_keyed(&self, key: &str) -> Option<BoxFuture<'_, Result<Child>>> {
        let _ = key;
        None
    }

    /// W9 (plan D6, owner W9-B): starts `request` so it outlives this process and answers its process id once it runs. Unlike
    /// [`ProcessHost::spawn`]: no job object (Windows: `CREATE_BREAKAWAY_FROM_JOB`, failing loudly rather than starting inside the
    /// job when breakaway is not allowed), no pipes and no inherited handle, the environment exactly as given (no `NO_COLOR`), the
    /// window hidden only when asked, and never a new process group (Windows' `CREATE_NEW_PROCESS_GROUP` would make the child and all it
    /// starts ignore Ctrl+C, as C#'s `Process.Start` does not); every handle closed at once. Only the update modules call it (a CI grep, as for
    /// the elevation verb). The default answers `Unsupported` (the Mac's until its stage).
    fn start_detached(&self, _request: DetachedRequest) -> Result<u32> {
        Err(PlatformError::unsupported("ProcessHost", "start_detached"))
    }

    /// W9-B: [`ProcessHost::start_detached`], except that when this process sits in a job that lets no child break away, the child
    /// starts in that job instead of failing (Windows; C#'s `Process.Start`, which never breaks away). For the app an update helper
    /// starts again: the helper's own job would hold the app C#'s helper started just the same, and refusing there would roll back a
    /// swap already done. The helper's own start keeps [`ProcessHost::start_detached`]'s refusal (such a job could end it half-way).
    /// The default is `start_detached` (an OS without jobs has nothing to stay in).
    fn start_detached_or_in_job(&self, request: DetachedRequest) -> Result<u32> {
        self.start_detached(request)
    }

    /// W9-E: a process that outlives this one, as [`ProcessHost::start_detached`] starts it (no job, no pipes, no inherited handle, the
    /// environment exactly as given, never a new process group), whose exit the app still waits for and which it can end alone (C#'s
    /// `Process.Start` then `WaitForExitAsync` / `Kill(entireProcessTree: false)`). When this process sits in a job that lets no child
    /// break away, the child starts in that job (Windows; C#'s `Process.Start` never breaks away). For the Ouroboros dashboard daemon's
    /// start, which C# leaves running: the start exits once its daemon is up, and the daemon must not die with the app. The default
    /// answers `Unsupported` (the Mac's until its stage).
    fn start_detached_waitable(&self, _request: DetachedRequest) -> Result<Box<dyn DetachedChild>> {
        Err(PlatformError::unsupported("ProcessHost", "start_detached_waitable"))
    }

    /// How a CLI found at `program` starts with `args` (C# `ProviderCatalog.StartCli`): `env` laid over this process's environment,
    /// then `NO_COLOR=1`. Here the program runs directly; Windows runs a `.cmd`/`.bat` shim (npm's `pi.cmd`) through
    /// `cmd.exe /d /s /c` with every argument quoted, and stops cmd.exe looking in the working folder (C# `WindowsCommand.Launch`).
    fn cli_request(&self, program: &Path, args: &[String], cwd: &Path, env: &BTreeMap<String, String>) -> Result<SpawnRequest> {
        let mut request = SpawnRequest::new(program, args.iter().cloned(), cwd);
        for (name, value) in env {
            request.env.insert(name.clone(), value.clone());
        }
        request.env.insert("NO_COLOR".to_string(), "1".to_string());
        Ok(request)
    }

    /// A shell pane's one-shot command (C# `RunManager.ExecuteAsync`, the `shell` kind): `/bin/sh -c <command>` here; on Windows
    /// `%ComSpec% /d /s /c "<command>"`, the command handed to cmd.exe as it was typed. `env` is laid over this process's
    /// environment, then `NO_COLOR=1`.
    fn shell_request(&self, command: &str, cwd: &Path, env: &BTreeMap<String, String>) -> SpawnRequest {
        let mut request = SpawnRequest::new("/bin/sh", ["-c", command], cwd);
        for (name, value) in env {
            request.env.insert(name.clone(), value.clone());
        }
        request.env.insert("NO_COLOR".to_string(), "1".to_string());
        request
    }
}

/// What [`capture`] collected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Captured {
    pub exit_code: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// Runs a child to its end (Swift `ProcessCapture.run`): writes `input` and closes stdin, reads both outputs (each at most
/// `max_bytes`), waits. Past `timeout`, or with too much output, the child is killed and closed and the capture fails.
pub async fn capture(
    host: &dyn ProcessHost,
    request: SpawnRequest,
    input: Option<Vec<u8>>,
    timeout: Duration,
    max_bytes: usize,
) -> Result<Captured> {
    capture_child(host.spawn(request).await?, input, timeout, max_bytes).await
}

/// Capture an already started child. Callers with revocable approval can retain its
/// control and kill it if their request is cancelled before the timeout.
pub async fn capture_child(mut child: Child, input: Option<Vec<u8>>, timeout: Duration, max_bytes: usize) -> Result<Captured> {
    let control = child.control();
    let (stdin, stdout, stderr) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    let waiting = control.clone();
    let work = async move {
        let write = async move {
            if let Some(mut pipe) = stdin {
                if let Some(input) = input {
                    pipe.write_all(&input).await?;
                }
                pipe.shutdown().await?;
            }
            Ok::<(), PlatformError>(())
        };
        let (written, out, err) = tokio::join!(write, read_bounded(stdout, max_bytes), read_bounded(stderr, max_bytes));
        // A child that closed its stdin before reading all of it is not a failure of the capture.
        drop(written);
        let exit_code = waiting.wait().await?;
        Ok::<Captured, PlatformError>(Captured { exit_code, stdout: out?, stderr: err? })
    };
    let outcome = match tokio::time::timeout(timeout, work).await {
        Ok(outcome) => outcome,
        Err(_) => Err(PlatformError::TimedOut("capture")),
    };
    if outcome.is_err() {
        control.kill();
    }
    let closed = control.close().await;
    let captured = outcome?;
    closed?;
    Ok(captured)
}

async fn read_bounded(reader: Option<ChildReader>, max_bytes: usize) -> Result<Vec<u8>> {
    let Some(mut reader) = reader else { return Ok(vec![]) };
    let mut out = Vec::new();
    let mut buffer = vec![0u8; 8192];
    loop {
        let read = reader.read(&mut buffer).await?;
        if read == 0 {
            return Ok(out);
        }
        if out.len() + read > max_bytes {
            return Err(PlatformError::TooLarge(max_bytes));
        }
        out.extend_from_slice(&buffer[..read]);
    }
}
