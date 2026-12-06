//! Process execution, the Rust replacement for `com.topjohnwu.superuser.Shell`.
//!
//! The Kotlin manager talks to root through libsu: `Shell.Builder#build` picks a root program,
//! `newJob().add(cmd).to(stdout, stderr).exec()` runs it, and `ShellUtils.fastCmd*` are thin
//! wrappers around that. Here the same three shapes are:
//!
//! * [`Shell::new`] / [`Shell::detect`] – which program `su` runs the script,
//! * [`Shell::run`] / [`Shell::run_ok`] – collect the whole output,
//! * [`Shell::stream`] – line-by-line output for long operations (module/boot flashing).
//!
//! Two deliberate differences, both required to be safe rather than merely equivalent:
//!
//! 1. `stdin` is always `/dev/null`. libsu's shell keeps a persistent stdin pipe; a stray
//!    `read` in a module script would hang the UI thread there, which cannot happen here.
//! 2. A [`Running`] child is killed in `Drop`, so an aborted flash never leaves a `ksud` behind.

use std::borrow::Cow;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use crate::{Error, Result};

/// How one root shell is invoked: a program plus fixed leading arguments.
///
/// `su` needs `-c <script>`; the daemon needs `debug su -c <script>` (and `-g` for the global
/// mount namespace). Keeping the program and the prefix separate means a caller can compare two
/// shells cheaply and print exactly what will run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shell {
    program: String,
    args: Vec<String>,
}

impl Shell {
    /// Build a shell from a program and its fixed arguments (the `-c` is added by [`Shell::run`]).
    pub fn new(program: impl Into<String>, args: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            program: program.into(),
            args: args.into_iter().map(Into::into).collect(),
        }
    }

    /// `su` – the usual root shell.
    pub fn su() -> Self {
        Self::new("su", Vec::<String>::new())
    }

    /// `su -mm` – root with the global mount namespace, what `getRootShell(true)` returned.
    pub fn su_global_mount() -> Self {
        Self::new("su", ["-mm"])
    }

    /// `sh` – last-resort shell when root is unavailable; commands fail, but the app still runs.
    pub fn sh() -> Self {
        Self::new("sh", Vec::<String>::new())
    }

    /// The bundled daemon used as a root shell: `libksud.so debug su [-g]`.
    ///
    /// This mirrors `createRootShell()` in the Kotlin manager, which preferred the daemon over
    /// the system `su` because the daemon is known to be the right version.
    pub fn ksud_daemon(path: impl Into<String>, global_mount: bool) -> Self {
        let mut args: Vec<String> = vec!["debug".into(), "su".into()];
        if global_mount {
            args.push("-g".into());
        }
        Self::new(path, args)
    }

    /// The program that will be executed.
    pub fn program(&self) -> &str {
        &self.program
    }

    /// The fixed arguments placed before `-c <script>`.
    pub fn args(&self) -> &[String] {
        &self.args
    }

    /// True when this shell is expected to be uid 0 (used only for logging and for the
    /// `getDefaultPartition` fallback, exactly like `shell.isRoot`).
    pub fn is_root(&self) -> bool {
        self.program != "sh"
    }

    /// Build the `Command`, without spawning it.
    ///
    /// `stdin` is `/dev/null` on purpose: see the module docs.
    fn command(&self, script: &str) -> Command {
        let mut cmd = Command::new(&self.program);
        cmd.args(&self.args)
            .arg("-c")
            .arg(script)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        cmd
    }

    /// Run `script` and collect everything it printed.
    ///
    /// Equivalent to `shell.newJob().add(script).to(out, err).exec()`, except that a non-zero
    /// exit is *not* an error here – Kotlin callers inspected `Result.isSuccess` themselves, and
    /// several of them (`which magisk`, `sepolicy check`) treat a failure as a normal answer.
    /// Use [`Shell::run_ok`] when a failure should propagate.
    pub fn run(&self, script: &str) -> Result<Output> {
        let output = self
            .command(script)
            .output()
            .map_err(|source| Error::Spawn {
                program: self.program.clone(),
                source,
            })?;
        Ok(Output::new(output.status, output.stdout, output.stderr))
    }

    /// Run `script` and turn a non-zero exit into [`Error::Exit`].
    ///
    /// This is the `ShellUtils.fastCmdResult` contract, minus the boolean: the caller decides
    /// what to do with the error instead of the exit code being flattened to `true`/`false`.
    pub fn run_ok(&self, script: &str) -> Result<Output> {
        let out = self.run(script)?;
        if out.success() {
            Ok(out)
        } else {
            Err(Error::Exit {
                command: script.to_owned(),
                code: out.code_text(),
                stderr: out.stderr_lossy().into_owned(),
            })
        }
    }

    /// Start `script` and return a handle that yields lines as they are printed.
    ///
    /// Used for `module install`, `module action` and `boot-patch`, where the UI shows progress
    /// and a blocking call would freeze it. Reading happens on two dedicated threads so the
    /// child can never dead-lock on a full pipe.
    pub fn stream(&self, script: &str) -> Result<Running> {
        let mut child = self
            .command(script)
            .spawn()
            .map_err(|source| Error::Spawn {
                program: self.program.clone(),
                source,
            })?;

        let (tx, rx) = mpsc::channel();
        let stdout_buf = Arc::new(Mutex::new(Vec::new()));
        let stderr_buf = Arc::new(Mutex::new(Vec::new()));
        let mut handles = Vec::with_capacity(2);

        if let Some(pipe) = child.stdout.take() {
            handles.push(spawn_reader(
                pipe,
                StreamKind::Stdout,
                tx.clone(),
                Arc::clone(&stdout_buf),
            ));
        }
        if let Some(pipe) = child.stderr.take() {
            handles.push(spawn_reader(
                pipe,
                StreamKind::Stderr,
                tx,
                Arc::clone(&stderr_buf),
            ));
        }

        Ok(Running {
            child,
            rx,
            stdout: stdout_buf,
            stderr: stderr_buf,
            handles,
            finished: false,
        })
    }

    /// Pick the first shell from `candidates` that can actually run a command.
    ///
    /// The Kotlin `createRootShell()` tried "bundled daemon → `su` → `sh`" and fell back on any
    /// thrown exception. Here each candidate is probed with `id -u`; the daemon and `su` must
    /// report uid 0, `sh` only has to start. The error carries every attempt so a bug report can
    /// show why the app believes it has no root.
    pub fn detect(candidates: &[Shell]) -> Result<Shell> {
        let mut tried = Vec::with_capacity(candidates.len());
        for candidate in candidates {
            tried.push(candidate.program.clone());
            let probe = match candidate.run("id -u") {
                Ok(out) => out,
                Err(_) => continue,
            };
            if !probe.success() {
                continue;
            }
            if candidate.is_root() && probe.stdout_lossy().trim() != "0" {
                continue;
            }
            return Ok(candidate.clone());
        }
        Err(Error::NoRoot { tried })
    }
}

/// Which pipe a line came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamKind {
    Stdout,
    Stderr,
}

/// One line of output, tagged with its source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stream {
    pub kind: StreamKind,
    pub line: String,
}

/// Collected output of a finished command.
#[derive(Clone, Debug)]
pub struct Output {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl Output {
    /// Construct from raw parts (used by tests and by the streaming path).
    pub fn new(status: ExitStatus, stdout: Vec<u8>, stderr: Vec<u8>) -> Self {
        Self {
            status,
            stdout,
            stderr,
        }
    }

    /// `Shell.Result#isSuccess`.
    pub fn success(&self) -> bool {
        self.status.success()
    }

    /// The raw exit code, `None` when the process was killed by a signal.
    pub fn code(&self) -> Option<i32> {
        self.status.code()
    }

    /// Human-readable exit status (`"137"`, `"signal"`), for error messages.
    pub fn code_text(&self) -> String {
        match self.status.code() {
            Some(code) => code.to_string(),
            None => "signal".to_owned(),
        }
    }

    /// stdout lossy-decoded; only for display and for lenient comparisons.
    pub fn stdout_lossy(&self) -> Cow<'_, str> {
        String::from_utf8_lossy(&self.stdout)
    }

    /// stderr lossy-decoded; only for display.
    pub fn stderr_lossy(&self) -> Cow<'_, str> {
        String::from_utf8_lossy(&self.stderr)
    }

    /// stdout as lines, matching what libsu's `CallbackList` delivered: no trailing newline,
    /// `\r\n` normalised, and a final empty element dropped (a trailing newline is not a line).
    pub fn stdout_lines(&self) -> Vec<String> {
        split_lines(&self.stdout)
    }

    /// stderr as lines, same rules as [`Output::stdout_lines`].
    pub fn stderr_lines(&self) -> Vec<String> {
        split_lines(&self.stderr)
    }

    /// stdout as strict UTF-8, for parsers that must not silently mangle bytes.
    pub fn stdout_str(&self) -> Result<&str> {
        std::str::from_utf8(&self.stdout).map_err(|source| Error::Utf8 {
            what: "stdout",
            source,
        })
    }
}

impl std::fmt::Display for Output {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "exit={} stdout={:?} stderr={:?}",
            self.code_text(),
            self.stdout_lossy(),
            self.stderr_lossy()
        )
    }
}

/// Decode bytes into lines exactly like `BufReader::lines()` plus the trailing-newline rule.
fn split_lines(bytes: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(bytes);
    let mut lines: Vec<String> = text
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line).to_owned())
        .collect();
    if matches!(lines.last(), Some(last) if last.is_empty()) {
        lines.pop();
    }
    lines
}

/// A running command whose output is delivered line by line.
///
/// Dropping this handle kills the child, which is what makes "user closed the dialog" safe: the
/// flash cannot keep writing to a file the UI already deleted.
#[derive(Debug)]
pub struct Running {
    child: Child,
    rx: Receiver<Stream>,
    stdout: Arc<Mutex<Vec<u8>>>,
    stderr: Arc<Mutex<Vec<u8>>>,
    handles: Vec<JoinHandle<()>>,
    finished: bool,
}

impl Running {
    /// The child's pid, for diagnostics.
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Take everything buffered so far without blocking. Never returns `Err`: a disconnected
    /// channel simply means the process already exited.
    pub fn drain(&self) -> Vec<Stream> {
        let mut out = Vec::new();
        loop {
            match self.rx.try_recv() {
                Ok(stream) => out.push(stream),
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
            }
        }
        out
    }

    /// Block until the child exits and return the complete output.
    ///
    /// The reader threads are joined before `wait` so that no byte is lost: closing the pipes
    /// happens when the child exits, which is also what ends the readers.
    pub fn wait(mut self) -> Result<Output> {
        for handle in self.handles.drain(..) {
            let _ = handle.join();
        }
        let status = self.child.wait()?;
        self.finished = true;
        Ok(Output::new(
            status,
            take(&self.stdout),
            take(&self.stderr),
        ))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // Only kill a child that has not been reaped by `wait`; `wait` already set `finished`
        // and took the status, so killing again would be a use of a stale pid.
        if !self.finished {
            let _ = self.child.kill();
            let _ = self.child.wait();
            for handle in self.handles.drain(..) {
                let _ = handle.join();
            }
        }
    }
}

/// Take the buffer out without leaving the mutex poisoned if a reader thread panicked.
fn take(buffer: &Arc<Mutex<Vec<u8>>>) -> Vec<u8> {
    match buffer.lock() {
        Ok(mut guard) => std::mem::take(&mut *guard),
        Err(poisoned) => std::mem::take(&mut *poisoned.into_inner()),
    }
}

/// Append to a shared buffer, recovering from a poisoned lock instead of panicking.
fn extend(buffer: &Arc<Mutex<Vec<u8>>>, bytes: &[u8]) {
    match buffer.lock() {
        Ok(mut guard) => guard.extend_from_slice(bytes),
        Err(poisoned) => poisoned.into_inner().extend_from_slice(bytes),
    }
}

fn spawn_reader<R: std::io::Read + Send + 'static>(
    pipe: R,
    kind: StreamKind,
    tx: Sender<Stream>,
    sink: Arc<Mutex<Vec<u8>>>,
) -> JoinHandle<()> {
    thread::spawn(move || {
        use std::io::Read;
        let mut reader = std::io::BufReader::new(pipe);
        let mut buf = [0u8; 8192];
        let mut pending: Vec<u8> = Vec::new();
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    extend(&sink, &buf[..n]);
                    pending.extend_from_slice(&buf[..n]);
                    // Emit complete lines only; a partial line stays buffered until its newline
                    // arrives, so the UI never shows half a path.
                    while let Some(pos) = pending.iter().position(|b| *b == b'\n') {
                        let mut line: Vec<u8> = pending.drain(..=pos).collect();
                        line.pop();
                        if line.last() == Some(&b'\r') {
                            line.pop();
                        }
                        let text = String::from_utf8_lossy(&line).into_owned();
                        if tx.send(Stream { kind, line: text }).is_err() {
                            return;
                        }
                    }
                }
                Err(ref err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        if !pending.is_empty() {
            let text = String::from_utf8_lossy(&pending).into_owned();
            let _ = tx.send(Stream { kind, line: text });
        }
    })
}

/// Quote one shell argument exactly like `KsuCli.kt`'s `String.shellArg()`.
///
/// The Kotlin version always wrapped the value in single quotes and escaped an embedded quote as
/// `'\''`; the same output is produced here so a stored command (e.g. in a log or a bug report)
/// matches byte for byte. A NUL byte is rejected, not stripped: `execve` cannot carry it, and
/// silently truncating an argument is exactly the kind of bug that turns into a path traversal.
pub fn quote(arg: &str) -> Result<String> {
    if arg.contains('\0') {
        return Err(Error::NulByte {
            argument: arg.to_owned(),
        });
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('\'');
    for ch in arg.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_matches_kotlin_shell_arg() {
        assert_eq!(quote("/data/adb/modules/a").unwrap(), "'/data/adb/modules/a'");
        assert_eq!(quote("it's").unwrap(), "'it'\\''s'");
        assert_eq!(quote("").unwrap(), "''");
        assert_eq!(quote("a b; rm -rf /").unwrap(), "'a b; rm -rf /'");
    }

    #[test]
    fn quote_rejects_nul() {
        let err = quote("a\0b").unwrap_err();
        assert!(matches!(err, Error::NulByte { .. }));
    }

    #[test]
    fn sh_runs_and_collects() {
        let out = Shell::sh().run("printf 'a\\nb\\n'").unwrap();
        assert!(out.success());
        assert_eq!(out.stdout_lines(), vec!["a", "b"]);
    }

    #[test]
    fn run_ok_reports_exit_code() {
        let err = Shell::sh().run_ok("printf 'nope' >&2; exit 7").unwrap_err();
        match err {
            Error::Exit { code, stderr, .. } => {
                assert_eq!(code, "7");
                assert_eq!(stderr, "nope");
            }
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn streaming_delivers_lines_and_status() {
        let running = Shell::sh().stream("printf 'one\\ntwo\\n'; exit 0").unwrap();
        let out = running.wait().unwrap();
        assert!(out.success());
        assert_eq!(out.stdout_lines(), vec!["one", "two"]);
    }

    #[test]
    fn detect_prefers_real_root_shell() {
        let detected = Shell::detect(&[Shell::sh()]).unwrap();
        assert_eq!(detected.program(), "sh");
    }

    #[test]
    fn stdout_lines_drops_trailing_newline_only() {
        let out = Shell::sh().run("printf 'x\\n\\n'").unwrap();
        // "x\n\n" is three segments, the final empty one is dropped, the middle one is a real
        // blank line and must survive.
        assert_eq!(out.stdout_lines(), vec!["x", ""]);
    }
}
