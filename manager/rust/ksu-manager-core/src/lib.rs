//! Manager-side logic of HyperSU, in Rust.
//!
//! This crate is the manager's logic outside Compose: the `KsuCli` shell layer
//! (`manager/app/src/main/java/com/sukisu/ultra/ui/util/KsuCli.kt`), the image/payload pipeline
//! (`core/tasks/ExtractImage.kt`, `Payload.kt`, `BootKernelVersion.kt`) and the byte channels
//! behind them (`core/utils/DataSourceChannel.kt`). It has **no Android dependency** on purpose:
//!
//! * every command string is built by [`Ksud`], so the exact text that reaches `su` is
//!   unit-testable,
//! * every parser in [`parse`] is a pure function with tests for the edge cases the Kotlin code
//!   handled by hand,
//! * process handling lives in [`shell`] behind RAII types, so a cancelled flash cannot leave a
//!   `ksud` process behind.
//!
//! The Compose UI keeps rendering exactly as before; it reaches this crate through the
//! `ksu-manager-jni` bridge, which exposes the same functions with the same names.

pub mod boot_version;
pub mod error;
pub mod extract;
pub mod http;
pub mod ksud;
pub mod model;
pub mod parse;
pub mod payload;
pub mod shell;
pub mod source;
pub mod zip;

pub use error::{Error, Result};
pub use extract::{probe, probe_payload, read_magic, ExtractImage};
pub use http::HttpSource;
pub use payload::{Manifest, Operation, Partition, Payload};
pub use source::{Channel, FileSource, MemorySource, Source};
pub use zip::{ZipArchive, ZipEntry};
pub use ksud::{Ksud, LocalRunner, RecordingRunner, Runner, StreamHandle};
pub use model::{
    BootConfig, BootPatchOptions, DynamicManagerConfig, FlashResult, LkmSelection, Module,
    ModuleState, ProbeResult,
};
pub use shell::{quote, Output, Running, Shell, Stream, StreamKind};
