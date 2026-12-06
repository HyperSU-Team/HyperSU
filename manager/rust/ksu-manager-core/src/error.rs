//! Error handling for the whole crate.
//!
//! The Kotlin original leaks three different failure models into its callers: `Shell.Result`
//! with a raw exit code, `runCatching { }.getOrNull()` that swallows everything, and a handful
//! of `throw IOException(...)` inside `catch (e: Exception)` blocks that turn into
//! `FlashResult(-1, e.message, false)`. Every one of those is represented here as a typed
//! variant, so a caller can tell "the daemon is missing" from "the shell died" from "the output
//! did not parse" without string matching.

use std::io;

/// Every failure the manager can observe, with enough context to be shown to a user.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The shell program itself could not be started (`ENOENT`, `EACCES`, …).
    ///
    /// Kotlin only saw this as a thrown exception at `Shell.Builder.build()` time; here it is
    /// distinguishable from a command that ran and failed.
    #[error("could not start `{program}`: {source}")]
    Spawn {
        program: String,
        #[source]
        source: io::Error,
    },

    /// The command ran but exited non-zero. `stderr` is lossy-decoded for display only.
    #[error("`{command}` failed ({code}): {stderr}")]
    Exit {
        command: String,
        code: String,
        stderr: String,
    },

    /// A shell argument contained a NUL byte.
    ///
    /// Kotlin's `shellArg()` used `require('\u0000' !in this)`, which threw
    /// `IllegalArgumentException`; a NUL byte can never reach a `CString`-based `execve`, so this
    /// stays a hard error instead of being silently stripped.
    #[error("shell arguments cannot contain a NUL byte: {argument:?}")]
    NulByte { argument: String },

    /// Output was not valid UTF-8 where text was expected.
    #[error("`{what}` produced invalid UTF-8: {source}")]
    Utf8 {
        what: &'static str,
        #[source]
        source: std::str::Utf8Error,
    },

    /// Output was valid UTF-8 but did not have the expected shape.
    #[error("could not parse {what}: {raw}")]
    Parse { what: &'static str, raw: String },

    /// A `#`-prefixed integer (boot config, feature value, umount flags) did not fit.
    #[error("`{value}` is not a valid {what}")]
    InvalidNumber {
        what: &'static str,
        value: String,
    },

    /// No usable root shell: every candidate in [`crate::shell::Shell::detect`] failed.
    #[error("no usable root shell, tried {tried:?}")]
    NoRoot { tried: Vec<String> },

    /// A byte stream did not have the expected shape: a ZIP, a payload, a boot header.
    ///
    /// Kotlin expressed these as `IOException("Invalid payload: …")`; the message is kept so a
    /// dialog shows exactly what it used to.
    #[error("{detail}")]
    Invalid { detail: String },

    /// Plain I/O failure (pipe closed, thread panicked and poisoned a lock, …).
    #[error(transparent)]
    Io(#[from] io::Error),

    /// `serde_json` failure, e.g. `ksud module list` printing something that is not an array.
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

impl Error {
    /// True when the failure means "the command ran and said no", which is the only class the
    /// Kotlin code ever mapped to a boolean result instead of an exception.
    pub fn is_command_failure(&self) -> bool {
        matches!(self, Error::Exit { .. })
    }

    /// A message safe to put in a toast/dialog: never includes a stack trace or a lock poison.
    pub fn user_message(&self) -> String {
        match self {
            Error::Exit { stderr, .. } if !stderr.trim().is_empty() => stderr.trim().to_owned(),
            Error::Spawn { program, .. } => format!("{program} is not available"),
            other => other.to_string(),
        }
    }
}

/// Crate-wide result alias.
pub type Result<T, E = Error> = std::result::Result<T, E>;
