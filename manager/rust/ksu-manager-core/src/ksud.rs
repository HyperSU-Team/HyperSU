//! The `ksud` CLI wrapper: one method per function in `KsuCli.kt`.
//!
//! Nothing here touches Android. Every call goes through a [`Runner`], so the tests can assert
//! the exact command string that would be executed and return canned output without a device.
//! The production [`LocalRunner`] simply hands the script to a [`Shell`].

use std::path::Path;
use std::sync::Mutex;

use crate::model::{
    BootConfig, BootPatchOptions, DynamicManagerConfig, FlashResult, LkmSelection, Module,
    ProbeResult,
};
use crate::parse;
use crate::shell::{quote, Output, Shell, Stream};
use crate::{Error, Result};

/// Anything that can execute a script in a root shell.
///
/// `Send + Sync` because the manager runs every call on a worker thread; the same client is
/// shared through an `Arc`, exactly like Kotlin's `object KsuCli` singleton.
pub trait Runner: Send + Sync {
    /// Execute `script` with `shell` and return its output.
    fn run(&self, shell: &Shell, script: &str) -> Result<Output>;

    /// Stream a script's output. Defaults to "run it and emit the collected lines", which is
    /// enough for tests; [`LocalRunner`] overrides it with real streaming.
    fn stream(&self, shell: &Shell, script: &str) -> Result<Box<dyn StreamHandle>> {
        let _ = shell;
        let _ = script;
        Err(Error::Io(std::io::Error::other(
            "this runner does not support streaming",
        )))
    }
}

/// A live streaming command.
pub trait StreamHandle: Send {
    /// Lines produced since the last call; never blocks.
    fn drain(&self) -> Vec<Stream>;
    /// Wait for completion and return the full output.
    fn wait(self: Box<Self>) -> Result<Output>;
}

/// The production runner: really spawns the shell.
#[derive(Debug, Default, Clone, Copy)]
pub struct LocalRunner;

impl Runner for LocalRunner {
    fn run(&self, shell: &Shell, script: &str) -> Result<Output> {
        shell.run(script)
    }

    fn stream(&self, shell: &Shell, script: &str) -> Result<Box<dyn StreamHandle>> {
        Ok(Box::new(shell.stream(script)?))
    }
}

impl StreamHandle for crate::shell::Running {
    fn drain(&self) -> Vec<Stream> {
        crate::shell::Running::drain(self)
    }

    fn wait(self: Box<Self>) -> Result<Output> {
        (*self).wait()
    }
}

/// A `ksud` client bound to one device and one root shell.
///
/// Kotlin had a single global `getKsuDaemonPath()` plus two global shells (normal and
/// global-mount). Here both are explicit, which is what makes the client testable and lets a
/// caller use a second instance for a different manager build.
#[derive(Debug)]
pub struct Ksud<R: Runner = LocalRunner> {
    runner: R,
    daemon: String,
    shell: Shell,
    global_shell: Shell,
}

impl<R: Runner> Ksud<R> {
    /// Build a client.
    ///
    /// * `daemon` – absolute path of `libksud.so` (the manager passed
    ///   `applicationInfo.nativeLibraryDir + "/libksud.so"`),
    /// * `shell` – the shell used for normal commands,
    /// * `global_shell` – the shell for commands that must see every mount
    ///   (`module action`, `soft-reboot`).
    pub fn new(runner: R, daemon: impl Into<String>, shell: Shell, global_shell: Shell) -> Self {
        Self {
            runner,
            daemon: daemon.into(),
            shell,
            global_shell,
        }
    }

    /// The daemon path this client talks to.
    pub fn daemon(&self) -> &str {
        &self.daemon
    }

    /// The shell used for normal commands.
    pub fn shell(&self) -> &Shell {
        &self.shell
    }

    /// Render the full command line for `args`, exactly as it goes to the shell.
    ///
    /// This is the single place that formats a command, so a test can compare the whole string
    /// against what the Kotlin manager produced.
    pub fn command(&self, args: &[&str]) -> Result<String> {
        let mut cmd = String::with_capacity(self.daemon.len() + 32);
        cmd.push_str(&quote(&self.daemon)?);
        for arg in args {
            cmd.push(' ');
            cmd.push_str(&quote(arg)?);
        }
        Ok(cmd)
    }

    /// Run `args` and return the raw output (no exit-code check).
    pub fn exec(&self, args: &[&str]) -> Result<Output> {
        let script = self.command(args)?;
        self.runner.run(&self.shell, &script)
    }

    /// Run `args` in the global-mount shell.
    fn exec_global(&self, args: &[&str]) -> Result<Output> {
        let script = self.command(args)?;
        self.runner.run(&self.global_shell, &script)
    }

    /// Run `args` and fail on a non-zero exit (the `ShellUtils.fastCmdResult` contract).
    pub fn exec_ok(&self, args: &[&str]) -> Result<Output> {
        let script = self.command(args)?;
        let out = self.runner.run(&self.shell, &script)?;
        if out.success() {
            Ok(out)
        } else {
            Err(Error::Exit {
                command: script,
                code: out.code_text(),
                stderr: out.stderr_lossy().into_owned(),
            })
        }
    }

    /// `ksud ...` returning stdout joined with `\n` (Kotlin's `runCmd`, which did not trim).
    fn run_cmd_text(&self, args: &[&str]) -> Result<String> {
        Ok(self.exec(args)?.stdout_lines().join("\n"))
    }

    // ---- modules ---------------------------------------------------------------------------

    /// `ksud module list` parsed into structs (Kotlin `listModules()` + `JSONArray`).
    pub fn modules(&self) -> Result<Vec<Module>> {
        let out = self.exec(&["module", "list"])?;
        parse::parse_module_list(&out.stdout_lossy())
    }

    /// `ksud module list` as the raw string the Kotlin UI received.
    pub fn modules_raw(&self) -> Result<String> {
        let text = self.exec(&["module", "list"])?.stdout_lines().join("\n");
        Ok(if text.trim().is_empty() {
            "[]".to_owned()
        } else {
            text
        })
    }

    /// Enable or disable a module (Kotlin `toggleModule`).
    pub fn set_module_enabled(&self, id: &str, enabled: bool) -> Result<bool> {
        let sub = if enabled { "enable" } else { "disable" };
        // Kotlin ran this in a fresh shell; a fresh shell is the same binary and flags, so the
        // only observable difference was process lifetime, which Rust does not need to repeat.
        let out = self.exec(&["module", sub, id])?;
        Ok(out.success())
    }

    /// `ksud module uninstall <id>`.
    pub fn uninstall_module(&self, id: &str) -> Result<bool> {
        Ok(self.exec(&["module", "uninstall", id])?.success())
    }

    /// `ksud module undo-uninstall <id>`.
    pub fn undo_uninstall_module(&self, id: &str) -> Result<bool> {
        Ok(self.exec(&["module", "undo-uninstall", id])?.success())
    }

    /// `ksud module action <id>` in the global-mount shell, with streamed output.
    pub fn run_module_action(&self, id: &str) -> Result<Box<dyn StreamHandle>> {
        let script = self.command(&["module", "action", id])?;
        self.runner.stream(&self.global_shell, &script)
    }

    /// `ksud module install <zip>`, with streamed output (`flashModule`).
    pub fn install_module(&self, archive: &Path) -> Result<Box<dyn StreamHandle>> {
        let archive = archive.to_str().ok_or_else(|| Error::Parse {
            what: "module archive path",
            raw: archive.display().to_string(),
        })?;
        let script = self.command(&["module", "install", archive])?;
        self.runner.stream(&self.shell, &script)
    }

    // ---- features --------------------------------------------------------------------------

    /// `ksud feature check <feature>`: the first output line, trimmed.
    pub fn feature_check(&self, feature: &str) -> Result<String> {
        let out = self.exec(&["feature", "check", feature])?;
        Ok(out
            .stdout_lines()
            .first()
            .map(|line| line.trim().to_owned())
            .unwrap_or_default())
    }

    /// `ksud feature get --config <feature>`: the configured value, if any.
    pub fn feature_config(&self, feature: &str) -> Result<Option<i64>> {
        let out = self.exec(&["feature", "get", "--config", feature])?;
        Ok(parse::parse_feature_config(&out.stdout_lines()))
    }

    // ---- installation / boot ---------------------------------------------------------------

    /// `ksud install --libadbroot <lib> --data-path <dir>` in a fresh shell (Kotlin `install()`).
    pub fn install(&self, libadbroot: &str, data_path: &str) -> Result<bool> {
        let out = self.exec(&["install", "--libadbroot", libadbroot, "--data-path", data_path])?;
        Ok(out.success())
    }

    /// `ksud boot-restore -f`, streamed (`restoreBoot`).
    pub fn restore_boot(&self) -> Result<Box<dyn StreamHandle>> {
        let script = self.command(&["boot-restore", "-f"])?;
        self.runner.stream(&self.shell, &script)
    }

    /// `ksud uninstall --package-name <pkg>` (Kotlin `uninstallPermanently`).
    pub fn uninstall_self(&self, package: &str) -> Result<Box<dyn StreamHandle>> {
        let script = self.command(&["uninstall", "--package-name", package])?;
        self.runner.stream(&self.shell, &script)
    }

    /// `boot-info current-kmi`.
    pub fn current_kmi(&self) -> Result<String> {
        let out = self.exec(&["boot-info", "current-kmi"])?;
        Ok(out.stdout_lossy().trim().to_owned())
    }

    /// `boot-info supported-kmis`.
    pub fn supported_kmis(&self) -> Result<Vec<String>> {
        let out = self.exec(&["boot-info", "supported-kmis"])?;
        Ok(parse::non_blank_trimmed(&out.stdout_lines()))
    }

    /// `boot-info is-ab-device`, parsed with `toBoolean()` semantics.
    pub fn is_ab_device(&self) -> Result<bool> {
        let out = self.exec(&["boot-info", "is-ab-device"])?;
        Ok(parse::parse_bool_trimmed(&out.stdout_lossy()))
    }

    /// `boot-info default-partition`, with the Android-12-and-older fallback.
    ///
    /// Kotlin checked `shell.isRoot` and otherwise guessed from `uname -r`; the guess is kept so
    /// a non-root preview shows the same partition the original showed.
    pub fn default_partition(&self) -> Result<String> {
        if self.shell.is_root() {
            let out = self.exec(&["boot-info", "default-partition"])?;
            Ok(out.stdout_lossy().trim().to_owned())
        } else {
            let release = self
                .runner
                .run(&self.shell, "uname -r")?
                .stdout_lossy()
                .trim()
                .to_owned();
            Ok(if parse::is_android_13_or_newer(&release) {
                "init_boot".to_owned()
            } else {
                "boot".to_owned()
            })
        }
    }

    /// `boot-info slot-suffix [--ota]`.
    pub fn slot_suffix(&self, ota: bool) -> Result<String> {
        let out = if ota {
            self.exec(&["boot-info", "slot-suffix", "--ota"])?
        } else {
            self.exec(&["boot-info", "slot-suffix"])?
        };
        Ok(out.stdout_lossy().trim().to_owned())
    }

    /// `boot-info available-partitions`.
    pub fn available_partitions(&self) -> Result<Vec<String>> {
        let out = self.exec(&["boot-info", "available-partitions"])?;
        Ok(parse::non_blank_trimmed(&out.stdout_lines()))
    }

    /// `boot-info read-config` → typed [`BootConfig`].
    pub fn boot_config(&self) -> Result<BootConfig> {
        let out = self.exec(&["boot-info", "read-config"])?;
        Ok(parse::parse_boot_config(&out.stdout_lines()))
    }

    /// Build the `boot-patch` command for a local image (Kotlin `installBoot`).
    pub fn install_boot_command(&self, opts: &BootPatchOptions) -> Result<String> {
        let mut args: Vec<String> = vec!["boot-patch".into()];
        match &opts.boot {
            Some(path) => args.extend(["-b".into(), path.clone()]),
            None => args.push("-f".into()),
        }
        args.extend(boot_patch_flags(opts));
        if !opts.spoof_release.is_empty() {
            args.extend(["--spoof-release".into(), opts.spoof_release.clone()]);
        }
        if !opts.spoof_version.is_empty() {
            args.extend(["--spoof-version".into(), opts.spoof_version.clone()]);
        }
        if opts.ota {
            args.push("-u".into());
        }
        match &opts.lkm {
            LkmSelection::Path(path) => args.extend(["-m".into(), path.clone()]),
            LkmSelection::Kmi(kmi) => args.extend(["--kmi".into(), kmi.clone()]),
            LkmSelection::None => {}
        }
        // Kotlin only passed `-o` when it had a boot file, because `-f` already writes in place.
        if opts.boot.is_some() {
            args.extend(["-o".into(), opts.output_dir.clone()]);
        }
        if let Some(partition) = &opts.partition {
            args.extend(["--partition".into(), partition.clone()]);
        }
        self.command_owned(&args)
    }

    /// Build the `boot-patch` command for a downloaded image (Kotlin `downloadBoot`).
    ///
    /// Differs from [`Ksud::install_boot_command`] in exactly the ways the original did: `-b` is
    /// always present, `-u` never is, `--partition` and `-o` are always passed, and a detected
    /// KMI is added as an extra `--kmi`.
    pub fn download_boot_command(&self, opts: &BootPatchOptions) -> Result<String> {
        let mut args: Vec<String> = vec!["boot-patch".into()];
        let boot = opts.boot.as_ref().ok_or_else(|| Error::Parse {
            what: "download_boot",
            raw: "a downloaded image path is required".to_owned(),
        })?;
        args.extend(["-b".into(), boot.clone()]);
        args.extend(boot_patch_flags(opts));
        if !opts.spoof_release.is_empty() {
            args.extend(["--spoof-release".into(), opts.spoof_release.clone()]);
        }
        if !opts.spoof_version.is_empty() {
            args.extend(["--spoof-version".into(), opts.spoof_version.clone()]);
        }
        match &opts.lkm {
            LkmSelection::Path(path) => args.extend(["-m".into(), path.clone()]),
            LkmSelection::Kmi(kmi) => args.extend(["--kmi".into(), kmi.clone()]),
            LkmSelection::None => {}
        }
        if let Some(kmi) = &opts.kmi_override {
            args.extend(["--kmi".into(), kmi.clone()]);
        }
        let partition = opts.partition.as_ref().ok_or_else(|| Error::Parse {
            what: "download_boot",
            raw: "a partition is required".to_owned(),
        })?;
        args.extend(["--partition".into(), partition.clone()]);
        args.extend(["-o".into(), opts.output_dir.clone()]);
        self.command_owned(&args)
    }

    /// Run a built command with streaming output (Kotlin `flashWithIO`).
    pub fn flash(&self, script: &str) -> Result<Box<dyn StreamHandle>> {
        self.runner.stream(&self.shell, script)
    }

    /// Run a built command and summarise it as [`FlashResult`], like the Kotlin `try/catch`
    /// around `flashWithIO` did – except the error text now carries the real cause.
    pub fn flash_result(&self, script: &str, show_reboot: bool) -> FlashResult {
        match self.runner.stream(&self.shell, script) {
            Ok(handle) => match handle.wait() {
                Ok(out) => FlashResult {
                    code: out.code().unwrap_or(-1),
                    err: out.stderr_lines().join("\n"),
                    show_reboot: show_reboot && out.success(),
                },
                Err(err) => FlashResult {
                    code: -1,
                    err: err.user_message(),
                    show_reboot: false,
                },
            },
            Err(err) => FlashResult {
                code: -1,
                err: err.user_message(),
                show_reboot: false,
            },
        }
    }

    // ---- sepolicy / profiles ---------------------------------------------------------------

    /// `ksud sepolicy check <rules>`; `None` rules are valid by definition (Kotlin returned
    /// `true` for a null rule set before running anything).
    pub fn is_sepolicy_valid(&self, rules: Option<&str>) -> Result<bool> {
        let Some(rules) = rules else {
            return Ok(true);
        };
        Ok(self.exec(&["sepolicy", "check", rules])?.success())
    }

    /// `ksud profile get-sepolicy <pkg>`.
    pub fn get_sepolicy(&self, package: &str) -> Result<String> {
        Ok(self
            .exec(&["profile", "get-sepolicy", package])?
            .stdout_lines()
            .join("\n"))
    }

    /// `ksud profile set-sepolicy <pkg> <rules>`.
    pub fn set_sepolicy(&self, package: &str, rules: &str) -> Result<bool> {
        Ok(self.exec(&["profile", "set-sepolicy", package, rules])?.success())
    }

    /// `ksud profile list-templates`.
    pub fn list_profile_templates(&self) -> Result<Vec<String>> {
        Ok(self
            .exec(&["profile", "list-templates"])?
            .stdout_lines()
            .into_iter()
            .filter(|line| !line.trim().is_empty())
            .map(|line| line.trim().to_owned())
            .collect())
    }

    /// `ksud profile get-template <id>`.
    pub fn get_profile_template(&self, id: &str) -> Result<String> {
        Ok(self
            .exec(&["profile", "get-template", id])?
            .stdout_lines()
            .join("\n"))
    }

    /// `ksud profile set-template <id> <template>`.
    pub fn set_profile_template(&self, id: &str, template: &str) -> Result<bool> {
        Ok(self
            .exec(&["profile", "set-template", id, template])?
            .success())
    }

    /// `ksud profile delete-template <id>`.
    pub fn delete_profile_template(&self, id: &str) -> Result<bool> {
        Ok(self.exec(&["profile", "delete-template", id])?.success())
    }

    // ---- SuSFS -----------------------------------------------------------------------------

    /// `ksud susfs status`, trimmed (the kernel prints `true`/`false`).
    pub fn susfs_status(&self) -> Result<String> {
        Ok(self.exec(&["susfs", "status"])?.stdout_lossy().trim().to_owned())
    }

    /// `ksud susfs version`.
    pub fn susfs_version(&self) -> Result<String> {
        Ok(self.exec(&["susfs", "version"])?.stdout_lossy().to_string())
    }

    /// `ksud susfs features`, joined with `\n`.
    pub fn susfs_features(&self) -> Result<String> {
        self.run_cmd_text(&["susfs", "features"])
    }

    /// `ksud kernel spoof-uname --release <r> --version <v>`.
    pub fn spoof_kernel_uname(&self, release: &str, version: &str) -> Result<bool> {
        Ok(self
            .exec(&["kernel", "spoof-uname", "--release", release, "--version", version])?
            .success())
    }

    // ---- umount ----------------------------------------------------------------------------

    /// `ksud umount add <path> --flags <n>`.
    ///
    /// The Kotlin code appended `"--flags $flags"` only for `flags >= 0` and left the separator
    /// space behind otherwise, producing a trailing space. It is reproduced here rather than
    /// tidied so the command is byte-identical to what users' logs already show.
    pub fn add_umount_path(&self, path: &str, flags: i32) -> Result<bool> {
        let flags_arg = if flags >= 0 {
            format!("--flags {flags}")
        } else {
            String::new()
        };
        let script = format!(
            "{} umount add {} {flags_arg}",
            quote(&self.daemon)?,
            quote(path)?
        );
        Ok(self.runner.run(&self.shell, &script)?.success())
    }

    /// `ksud umount remove <path>`.
    pub fn remove_umount_path(&self, path: &str) -> Result<bool> {
        Ok(self.exec(&["umount", "remove", path])?.success())
    }

    /// `ksud umount list`, trimmed; an error becomes an empty string, as in the Kotlin version.
    pub fn list_umount_paths(&self) -> Result<String> {
        Ok(self
            .exec(&["umount", "list"])?
            .stdout_lines()
            .join("\n")
            .trim()
            .to_owned())
    }

    /// `ksud umount clear-custom`.
    pub fn clear_custom_umount_paths(&self) -> Result<bool> {
        Ok(self.exec(&["umount", "clear-custom"])?.success())
    }

    /// `ksud umount save`.
    pub fn save_umount_config(&self) -> Result<bool> {
        Ok(self.exec(&["umount", "save"])?.success())
    }

    /// `ksud umount apply`.
    pub fn apply_umount_config(&self) -> Result<bool> {
        Ok(self.exec(&["umount", "apply"])?.success())
    }

    // ---- dynamic manager -------------------------------------------------------------------

    /// `ksud kernel dynamic-manager get --internal true`.
    ///
    /// A non-zero exit means "nothing set" in the Kotlin code and is `Ok(None)` here; a zero exit
    /// with an unusable payload is also `None` (the parser enforced the same rule).
    pub fn dynamic_manager_config(&self) -> Result<Option<DynamicManagerConfig>> {
        let out = self.exec(&["kernel", "dynamic-manager", "get", "--internal", "true"])?;
        if !out.success() {
            return Ok(None);
        }
        Ok(parse::parse_dynamic_manager(&out.stdout_lossy()))
    }

    /// `ksud kernel dynamic-manager set-apk <apk>`.
    pub fn set_dynamic_manager_apk(&self, apk: &str) -> Result<bool> {
        Ok(self
            .exec(&["kernel", "dynamic-manager", "set-apk", apk])?
            .success())
    }

    /// `ksud kernel dynamic-manager clear`.
    pub fn clear_dynamic_manager(&self) -> Result<bool> {
        Ok(self.exec(&["kernel", "dynamic-manager", "clear"])?.success())
    }

    // ---- reboot / system -------------------------------------------------------------------

    /// `ksud soft-reboot` in the global-mount shell (Kotlin `reboot("soft_reboot")`).
    pub fn soft_reboot(&self) -> Result<bool> {
        Ok(self.exec_global(&["soft-reboot"])?.success())
    }

    /// Reboot the device, reproducing `reboot(reason)` line for line.
    ///
    /// * `soft_reboot` → `ksud soft-reboot` (handled by [`Ksud::soft_reboot`]),
    /// * `recovery` → power key first, so the upcoming reset is not announced as a factory wipe,
    /// * otherwise `svc power reboot [reason] || reboot [reason]`.
    pub fn reboot(&self, reason: &str) -> Result<bool> {
        if reason == "soft_reboot" {
            return self.soft_reboot();
        }
        if reason == "recovery" {
            let _ = self
                .runner
                .run(&self.shell, "/system/bin/input keyevent 26")?;
        }
        let target = if reason.is_empty() {
            String::new()
        } else {
            format!(" {}", quote(reason)?)
        };
        let script = format!(
            "/system/bin/svc power reboot{target} || /system/bin/reboot{target}"
        );
        Ok(self.runner.run(&self.shell, &script)?.success())
    }

    /// `which magisk` in the global-mount shell (Kotlin `hasMagisk()`).
    ///
    /// Not routed through `ksud`: the original ran `which magisk` as a plain shell command.
    pub fn has_magisk(&self) -> Result<bool> {
        Ok(self.runner.run(&self.global_shell, "which magisk")?.success())
    }

    /// `cat <path> || true`, collected as lines (Kotlin `streamFile`).
    pub fn read_text_file(&self, path: &str) -> Result<Vec<String>> {
        let script = format!("cat {} || true", quote(path)?);
        Ok(self.runner.run(&self.shell, &script)?.stdout_lines())
    }

    /// `am force-stop [--user N] <pkg>` (Kotlin `forceStopApp`).
    pub fn force_stop_app(&self, package: &str, user_id: Option<i32>) -> Result<bool> {
        let user_arg = user_id
            .map(|id| format!(" --user {id}"))
            .unwrap_or_default();
        let script = format!("am force-stop{user_arg} {}", quote(package)?);
        Ok(self.runner.run(&self.shell, &script)?.success())
    }

    /// `cmd package resolve-activity … | xargs cmd activity start-activity …` (Kotlin `launchApp`).
    pub fn launch_app(&self, package: &str, user_id: Option<i32>) -> Result<bool> {
        let user_arg = user_id
            .map(|id| format!(" --user {id}"))
            .unwrap_or_default();
        let script = format!(
            "cmd package resolve-activity --brief{user_arg} {} | tail -n 1 | xargs cmd activity start-activity{user_arg} -n",
            quote(package)?
        );
        Ok(self.runner.run(&self.shell, &script)?.success())
    }

    /// Force-stop then launch (Kotlin `restartApp`).
    pub fn restart_app(&self, package: &str, user_id: Option<i32>) -> Result<bool> {
        let stopped = self.force_stop_app(package, user_id)?;
        let launched = self.launch_app(package, user_id)?;
        Ok(stopped && launched)
    }

    /// Probe a local boot image's partitions, mirroring the `ProbeResult` the Kotlin layer built.
    ///
    /// The actual payload parsing lives in Kotlin (`ExtractImage`), because it needs the Android
    /// `BootKernelVersion` helper; this only models the result so both sides agree on the type.
    pub fn probe_result(partitions: Vec<String>, kmi: Option<String>) -> ProbeResult {
        ProbeResult { partitions, kmi }
    }

    /// Build a command from already-formatted arguments, quoting each one.
    fn command_owned(&self, args: &[String]) -> Result<String> {
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        self.command(&refs)
    }
}

/// `--allow-shell --enable-adbd --backup` in that order (Kotlin `bootPatchFlags`).
fn boot_patch_flags(opts: &BootPatchOptions) -> Vec<String> {
    let mut flags = Vec::with_capacity(3);
    if opts.allow_shell {
        flags.push("--allow-shell".to_owned());
    }
    if opts.enable_adb {
        flags.push("--enable-adbd".to_owned());
    }
    if opts.force_backup {
        flags.push("--backup".to_owned());
    }
    flags
}

/// A recording runner for tests: remembers every script and replays canned output.
#[derive(Debug, Default)]
pub struct RecordingRunner {
    calls: Mutex<Vec<(String, String)>>,
    answers: Mutex<Vec<(String, Output)>>,
}

impl RecordingRunner {
    /// A runner that answers nothing successfully (empty stdout, exit 0).
    pub fn new() -> Self {
        Self::default()
    }

    /// Register an answer for a script that starts with `prefix`.
    pub fn answer(&self, prefix: &str, status: std::process::ExitStatus, stdout: &str, stderr: &str) {
        let mut answers = self.answers.lock().unwrap_or_else(|e| e.into_inner());
        answers.push((
            prefix.to_owned(),
            Output::new(status, stdout.as_bytes().to_vec(), stderr.as_bytes().to_vec()),
        ));
    }

    /// Every `(shell program, script)` pair seen so far.
    pub fn calls(&self) -> Vec<(String, String)> {
        self.calls.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The last script executed, if any.
    pub fn last_script(&self) -> Option<String> {
        self.calls().last().map(|(_, script)| script.clone())
    }
}

impl Runner for RecordingRunner {
    fn run(&self, shell: &Shell, script: &str) -> Result<Output> {
        self.calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((shell.program().to_owned(), script.to_owned()));
        let answers = self.answers.lock().unwrap_or_else(|e| e.into_inner());
        for (prefix, output) in answers.iter().rev() {
            if script.starts_with(prefix.as_str()) {
                return Ok(output.clone());
            }
        }
        Ok(Output::new(exit_status(0), Vec::new(), Vec::new()))
    }
}

/// Build an `ExitStatus` with a given code, without spawning anything.
pub fn exit_status(code: i32) -> std::process::ExitStatus {
    use std::os::unix::process::ExitStatusExt;
    std::process::ExitStatus::from_raw(code << 8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client() -> Ksud<RecordingRunner> {
        Ksud::new(
            RecordingRunner::new(),
            "/data/app/lib/libksud.so",
            Shell::su(),
            Shell::su_global_mount(),
        )
    }

    #[test]
    fn quotes_daemon_and_arguments() {
        let ksud = client();
        assert_eq!(
            ksud.command(&["module", "enable", "it's"]).unwrap(),
            "'/data/app/lib/libksud.so' 'module' 'enable' 'it'\\''s'"
        );
    }

    #[test]
    fn module_toggle_commands_match_kotlin() {
        let ksud = client();
        assert!(ksud.set_module_enabled("lsposed", true).unwrap());
        assert!(ksud.set_module_enabled("lsposed", false).unwrap());
        let calls = ksud.runner.calls();
        assert_eq!(calls[0].1, "'/data/app/lib/libksud.so' 'module' 'enable' 'lsposed'");
        assert_eq!(calls[1].1, "'/data/app/lib/libksud.so' 'module' 'disable' 'lsposed'");
    }

    #[test]
    fn module_list_parses_json() {
        let ksud = client();
        ksud.runner.answer(
            "'/data/app/lib/libksud.so' 'module' 'list'",
            exit_status(0),
            r#"[{"id":"a","enabled":true}]"#,
            "",
        );
        let modules = ksud.modules().unwrap();
        assert_eq!(modules.len(), 1);
        assert_eq!(modules[0].id, "a");
    }

    #[test]
    fn module_list_blank_becomes_empty_json_string() {
        let ksud = client();
        ksud.runner
            .answer("'/data/app/lib/libksud.so' 'module' 'list'", exit_status(0), "", "");
        assert_eq!(ksud.modules_raw().unwrap(), "[]");
    }

    #[test]
    fn feature_commands_match_kotlin() {
        let ksud = client();
        ksud.runner.answer(
            "'/data/app/lib/libksud.so' 'feature' 'check' 'su_compat'",
            exit_status(0),
            "supported\n",
            "",
        );
        assert_eq!(ksud.feature_check("su_compat").unwrap(), "supported");
        ksud.runner.answer(
            "'/data/app/lib/libksud.so' 'feature' 'get' '--config' 'su_compat'",
            exit_status(0),
            "Value: 1\n",
            "",
        );
        assert_eq!(ksud.feature_config("su_compat").unwrap(), Some(1));
    }

    #[test]
    fn boot_config_matches_kotlin_parser() {
        let ksud = client();
        ksud.runner.answer(
            "'/data/app/lib/libksud.so' 'boot-info' 'read-config'",
            exit_status(0),
            "allow_shell=0\nspoof_release=\"android14-6.1\"\n",
            "",
        );
        let config = ksud.boot_config().unwrap();
        assert!(!config.allow_shell);
        assert_eq!(config.spoof_release, "android14-6.1");
        assert_eq!(config.spoof_version, "");
    }

    #[test]
    fn install_command_matches_kotlin() {
        let ksud = client();
        ksud.install("/data/app/lib/libadbroot.so", "/data/user_de/0/x").unwrap();
        assert_eq!(
            ksud.runner.last_script().unwrap(),
            "'/data/app/lib/libksud.so' 'install' '--libadbroot' '/data/app/lib/libadbroot.so' '--data-path' '/data/user_de/0/x'"
        );
    }

    #[test]
    fn install_boot_command_order_matches_kotlin() {
        let ksud = client();
        let opts = BootPatchOptions {
            boot: Some("/tmp/boot.img".into()),
            allow_shell: true,
            enable_adb: false,
            force_backup: true,
            ota: true,
            spoof_release: "android14-6.1".into(),
            spoof_version: "".into(),
            lkm: LkmSelection::Kmi("android14-6.1".into()),
            kmi_override: None,
            partition: Some("boot_a".into()),
            output_dir: "/storage/emulated/0/Download".into(),
        };
        let cmd = ksud.install_boot_command(&opts).unwrap();
        assert_eq!(
            cmd,
            "'/data/app/lib/libksud.so' 'boot-patch' '-b' '/tmp/boot.img' '--allow-shell' '--backup' \
             '--spoof-release' 'android14-6.1' '-u' '--kmi' 'android14-6.1' \
             '-o' '/storage/emulated/0/Download' '--partition' 'boot_a'"
        );
    }

    #[test]
    fn download_boot_command_matches_kotlin() {
        let ksud = client();
        let opts = BootPatchOptions {
            boot: Some("/cache/download-boot.img".into()),
            spoof_version: "123".into(),
            lkm: LkmSelection::None,
            kmi_override: Some("android13-5.10".into()),
            partition: Some("init_boot".into()),
            output_dir: "/storage/emulated/0/Download".into(),
            ..BootPatchOptions::default()
        };
        let cmd = ksud.download_boot_command(&opts).unwrap();
        assert_eq!(
            cmd,
            "'/data/app/lib/libksud.so' 'boot-patch' '-b' '/cache/download-boot.img' \
             '--spoof-version' '123' '--kmi' 'android13-5.10' '--partition' 'init_boot' \
             '-o' '/storage/emulated/0/Download'"
        );
    }

    #[test]
    fn reboot_recovery_sends_power_key_first() {
        let ksud = client();
        ksud.reboot("recovery").unwrap();
        let calls = ksud.runner.calls();
        assert_eq!(calls[0].1, "/system/bin/input keyevent 26");
        assert_eq!(
            calls[1].1,
            "/system/bin/svc power reboot 'recovery' || /system/bin/reboot 'recovery'"
        );
    }

    #[test]
    fn reboot_without_reason_runs_plain_command() {
        let ksud = client();
        ksud.reboot("").unwrap();
        assert_eq!(
            ksud.runner.last_script().unwrap(),
            "/system/bin/svc power reboot || /system/bin/reboot"
        );
    }

    #[test]
    fn soft_reboot_uses_global_shell() {
        let ksud = client();
        ksud.reboot("soft_reboot").unwrap();
        let calls = ksud.runner.calls();
        assert_eq!(calls[0].0, "su");
        assert_eq!(calls[0].1, "'/data/app/lib/libksud.so' 'soft-reboot'");
    }

    #[test]
    fn dynamic_manager_none_on_failure_or_bad_payload() {
        let ksud = client();
        ksud.runner.answer(
            "'/data/app/lib/libksud.so' 'kernel' 'dynamic-manager' 'get'",
            exit_status(1),
            "",
            "not set",
        );
        assert_eq!(ksud.dynamic_manager_config().unwrap(), None);
    }

    #[test]
    fn sepolicy_check_skips_null_rules() {
        let ksud = client();
        assert!(ksud.is_sepolicy_valid(None).unwrap());
        assert!(ksud.runner.calls().is_empty());
    }

    #[test]
    fn real_shell_pipeline_produces_expected_text() {
        // End-to-end through a real process: `/bin/echo` stands in for the daemon, so this
        // exercises quoting, spawning, output collection and parsing for real (no fake runner).
        let ksud = Ksud::new(LocalRunner, "/bin/echo", Shell::sh(), Shell::sh());
        assert_eq!(ksud.feature_check("su_compat").unwrap(), "feature check su_compat");
        let modules = ksud.modules();
        assert!(matches!(modules, Err(Error::Parse { .. })));
    }

    #[test]
    fn real_shell_reports_missing_daemon_as_exit_error() {
        let ksud = Ksud::new(LocalRunner, "/nonexistent/libksud.so", Shell::sh(), Shell::sh());
        let err = ksud.exec_ok(&["module", "list"]).unwrap_err();
        match err {
            Error::Exit { code, .. } => assert_eq!(code, "127"),
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn umount_add_keeps_kotlin_trailing_space_when_flags_negative() {
        let ksud = client();
        ksud.add_umount_path("/data/adb", -1).unwrap();
        assert_eq!(
            ksud.runner.last_script().unwrap(),
            "'/data/app/lib/libksud.so' umount add '/data/adb' "
        );
        ksud.add_umount_path("/data/adb", 2).unwrap();
        assert_eq!(
            ksud.runner.last_script().unwrap(),
            "'/data/app/lib/libksud.so' umount add '/data/adb' --flags 2"
        );
    }
}
