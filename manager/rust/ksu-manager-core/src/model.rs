//! Data types crossing the JNI boundary.
//!
//! Every struct here mirrors a Kotlin data class in `KsuCli.kt` / `data/model`, field for field,
//! so the manager UI keeps the same shape it already renders. `serde` is used both for parsing
//! `ksud` JSON and for producing the strings the JNI layer hands back to Kotlin.

use serde::{Deserialize, Serialize};

/// One installed module, as printed by `ksud module list`.
///
/// The daemon's JSON has grown over time (webui, metamodule, action flag, …). Unknown keys are
/// captured in `extra` instead of being rejected, so a newer `ksud` cannot break the manager;
/// known keys default to a sane value when absent, which is what the Kotlin parser did by hand.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct Module {
    /// Directory name under `/data/adb/modules`; the primary key everywhere in the UI.
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub description: String,
    /// Module is enabled (`disable` marker absent).
    #[serde(default)]
    pub enabled: bool,
    /// An update is staged next to the module.
    #[serde(default)]
    pub update: bool,
    /// Removal is pending a reboot.
    #[serde(default)]
    pub remove: bool,
    /// The module ships an `action.sh`.
    #[serde(default)]
    pub action: bool,
    /// The module ships a WebUI.
    #[serde(default)]
    pub web: bool,
    /// Anything the daemon adds in the future.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl Module {
    /// The single state the UI badge shows, with removal winning over update over enable.
    pub fn state(&self) -> ModuleState {
        if self.remove {
            ModuleState::RemovePending
        } else if self.update {
            ModuleState::UpdatePending
        } else if self.enabled {
            ModuleState::Enabled
        } else {
            ModuleState::Disabled
        }
    }
}

/// UI-level module state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModuleState {
    Enabled,
    Disabled,
    UpdatePending,
    RemovePending,
}

/// Options read back from a boot image by `ksud boot-info read-config`.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct BootConfig {
    pub allow_shell: bool,
    pub spoof_release: String,
    pub spoof_version: String,
}

/// The signature the kernel currently accepts as the dynamic (multi-manager) one.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct DynamicManagerConfig {
    pub size: i32,
    pub hash: String,
}

/// Result of a flashing operation, the same three fields as Kotlin's `FlashResult`.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct FlashResult {
    pub code: i32,
    pub err: String,
    pub show_reboot: bool,
}

impl FlashResult {
    /// `result.isSuccess` in the Kotlin code was `code == 0`.
    pub fn success(&self) -> bool {
        self.code == 0
    }
}

/// Which LKM to embed into a patched boot image.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum LkmSelection {
    /// The user picked a `.ko` file.
    Path(String),
    /// The user picked a KMI name (`--kmi`), no file.
    Kmi(String),
    /// Let `ksud` decide from the running kernel.
    #[default]
    None,
}

/// Everything `boot-patch` needs, mirroring `installBoot(...)` and `downloadBoot(...)`.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct BootPatchOptions {
    /// Boot image to patch; `None` means `-f` (patch the device's current boot partition).
    pub boot: Option<String>,
    pub allow_shell: bool,
    pub enable_adb: bool,
    pub force_backup: bool,
    /// OTA mode (`-u`); only meaningful for a local patch.
    pub ota: bool,
    pub spoof_release: String,
    pub spoof_version: String,
    pub lkm: LkmSelection,
    /// KMI forced by the caller (a downloaded image's KMI, which `ksud` cannot detect).
    pub kmi_override: Option<String>,
    pub partition: Option<String>,
    /// Where the patched image is written (`-o`).
    pub output_dir: String,
}

/// A probe result for a remote boot image, the subset of `ProbeResult` the CLI needs.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct ProbeResult {
    pub partitions: Vec<String>,
    pub kmi: Option<String>,
}
