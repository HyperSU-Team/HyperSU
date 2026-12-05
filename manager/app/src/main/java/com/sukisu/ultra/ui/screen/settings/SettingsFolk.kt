package com.sukisu.ultra.ui.screen.settings

import android.content.Intent
import android.util.Log
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Article
import androidx.compose.material.icons.automirrored.filled.Rule
import androidx.compose.material.icons.filled.Adb
import androidx.compose.material.icons.filled.AdminPanelSettings
import androidx.compose.material.icons.filled.BugReport
import androidx.compose.material.icons.filled.ContentCopy
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Description
import androidx.compose.material.icons.filled.DeveloperMode
import androidx.compose.material.icons.filled.Fence
import androidx.compose.material.icons.filled.Fingerprint
import androidx.compose.material.icons.filled.FlashOn
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.LayersClear
import androidx.compose.material.icons.filled.Palette
import androidx.compose.material.icons.filled.PhoneAndroid
import androidx.compose.material.icons.filled.RestartAlt
import androidx.compose.material.icons.filled.Security
import androidx.compose.material.icons.filled.Shield
import androidx.compose.material.icons.filled.SystemUpdateAlt
import androidx.compose.material.icons.rounded.Android
import androidx.compose.material.icons.rounded.Language
import androidx.compose.material.icons.rounded.SystemUpdate
import androidx.compose.material3.Icon
import androidx.compose.material3.SnackbarHostState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.core.net.toUri
import com.sukisu.ultra.Natives
import com.sukisu.ultra.R
import com.sukisu.ultra.ui.component.KsuIsValid
import com.sukisu.ultra.ui.component.ManagerUpdateDialog
import com.sukisu.ultra.ui.component.dialog.rememberLoadingDialog
import com.sukisu.ultra.ui.component.folk.FolkChoicePreference
import com.sukisu.ultra.ui.component.folk.FolkNavigationPreference
import com.sukisu.ultra.ui.component.folk.FolkScaffold
import com.sukisu.ultra.ui.component.folk.FolkSendLogSheet
import com.sukisu.ultra.ui.component.folk.FolkSettingsSectionGroup
import com.sukisu.ultra.ui.component.folk.FolkSwitchPreference
import com.sukisu.ultra.ui.component.folk.FolkTitleStyle
import com.sukisu.ultra.ui.component.folk.FolkValuePreference
import com.sukisu.ultra.ui.component.uninstalldialog.UninstallDialog
import com.sukisu.ultra.ui.util.GithubMirrors
import com.sukisu.ultra.ui.util.LocaleHelper
import com.sukisu.ultra.ui.util.ManagerUpdate
import com.sukisu.ultra.ui.util.ManagerUpdateChecker
import com.sukisu.ultra.ui.util.download
import com.sukisu.ultra.ui.util.installApk
import com.sukisu.ultra.ui.util.sha256Of
import kotlinx.coroutines.launch

/**
 * The settings hub in the FolkPatch design.
 *
 * Every row the old screen offered is here with the same gate: the KSU-only
 * rows stay inside [KsuIsValid], the feature switches keep their
 * supported/managed/unsupported summary and enablement, SuSFS appears
 * only when the kernel provides them, and soft reboot keeps the jailbreak-mode
 * lock. The UI-mode row is gone with the dual design, and the send-log sheet is
 * the single Folk implementation.
 */
@Composable
fun SettingPagerFolk(
    uiState: SettingsUiState,
    actions: SettingsScreenActions,
    bottomInnerPadding: Dp,
    isSusfsSupported: Boolean,
) {
    val snackBarHost = remember { SnackbarHostState() }
    val showUninstallDialog = rememberSaveable { mutableStateOf(false) }
    // The same gate KsuIsValid applies, as a value. Sections mix rows the kernel
    // provides with rows that are always available, so it is decided per row
    // instead of wrapping a whole section and leaving it empty. `version` needs
    // no test here: it is a non-null Int, and this only asks the driver whether
    // the app is its manager.
    val ksuValid = Natives.isManager
    var showBottomSheet by remember { mutableStateOf(false) }

    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var checking by remember { mutableStateOf(false) }
    var update by remember { mutableStateOf<ManagerUpdate?>(null) }
    val loadingDialog = rememberLoadingDialog()

    update?.let { available ->
        ManagerUpdateDialog(
            update = available,
            onDismiss = { update = null },
            onInstall = {
                val urls = available.apkUrls
                update = null
                if (urls.isNotEmpty()) {
                    scope.launch {
                        loadingDialog.show()
                        try {
                            // The release-asset host and its mirrors are different hosts; a timeout on
                            // the first one is the usual failure on a partly-reachable network, so the
                            // rest are tried before giving up.
                            var lastError: Throwable? = null
                            val installed = urls.any { url ->
                                runCatching {
                                    var downloaded: android.net.Uri? = null
                                    download(
                                        url,
                                        "HyperSU-${available.versionName}.apk",
                                        onDownloaded = { uri -> downloaded = uri },
                                    )
                                    val apk = downloaded ?: error("download returned no file")
                                    // The bytes may have come from an acceleration mirror, not from
                                    // GitHub: compare them with the digest the release publishes
                                    // before handing the file to the installer.
                                    val expected = available.apkDigest
                                    if (expected != null) {
                                        val actual = sha256Of(context, apk)
                                        if (!expected.equals(actual, ignoreCase = true)) {
                                            // A mirror that served something else left a file behind;
                                            // remove it rather than leaving a bad APK in Downloads.
                                            runCatching { context.contentResolver.delete(apk, null, null) }
                                            error("downloaded apk does not match the release digest")
                                        }
                                    }
                                    if (!installApk(context, apk)) {
                                        error("no package installer available")
                                    }
                                }.onFailure { error ->
                                    // runCatching catches cancellation too; the manual check must not
                                    // keep trying mirrors after the screen is gone.
                                    if (error is kotlinx.coroutines.CancellationException) throw error
                                    lastError = error
                                }.onSuccess {
                                    // Remember which acceleration host worked, so the next download (a
                                    // theme, a module) starts there instead of on the blocked host.
                                    GithubMirrors.recordSuccess(url)
                                }.isSuccess
                            }
                            if (!installed) {
                                Log.w("SettingsFolk", "manager update download failed", lastError)
                                snackBarHost.showSnackbar(
                                    context.getString(R.string.settings_manager_update_failed),
                                )
                                // Falling back to the release page at least leaves the user with a
                                // working way to get the build.
                                runCatching {
                                    context.startActivity(
                                        Intent(Intent.ACTION_VIEW, available.pageUrl.toUri()),
                                    )
                                }
                            }
                        } finally {
                            loadingDialog.hide()
                        }
                    }
                }
            },
            onOpenPage = {
                update = null
                runCatching {
                    context.startActivity(
                        Intent(Intent.ACTION_VIEW, available.pageUrl.toUri()),
                    )
                }
            },
        )
    }

    UninstallDialog(
        show = showUninstallDialog.value,
        onDismissRequest = { showUninstallDialog.value = false },
    )

    val languageSystemLabel = stringResource(R.string.settings_language_system)
    val languageTags = remember { listOf(LocaleHelper.SYSTEM) + LocaleHelper.SUPPORTED_TAGS }
    val languageNames = remember(languageSystemLabel) {
        languageTags.map { if (it.isEmpty()) languageSystemLabel else LocaleHelper.displayName(it) }
    }

    FolkScaffold(
        title = stringResource(R.string.settings),
        titleStyle = FolkTitleStyle.Flexible,
        snackbarHostState = snackBarHost,
        // The shell reserves the bottom bar and passes its height in as bottomInnerPadding, so
        // reserving it again here would add both allowances and push the last row under the bar.
        addBottomClearance = false,
    ) { innerPadding ->
        LazyColumn(
            modifier = Modifier
                .fillMaxSize()
                .padding(top = innerPadding.calculateTopPadding()),
            contentPadding = PaddingValues(
                bottom = bottomInnerPadding + innerPadding.calculateBottomPadding() + 16.dp,
            ),
        ) {
            // Appearance: the theme and language pages, and which facts the home card lists.
            item {
                FolkSettingsSectionGroup(title = stringResource(R.string.settings_group_appearance)) {
                    item {
                        val languageIndex = languageTags.indexOf(uiState.appLanguage)
                            .coerceAtLeast(0)
                        FolkValuePreference(
                            title = stringResource(R.string.settings_language),
                            summary = stringResource(R.string.settings_language_summary),
                            icon = Icons.Rounded.Language,
                            value = languageNames[languageIndex],
                            onClick = actions.onOpenLanguage,
                        )
                    }
                    item {
                        FolkNavigationPreference(
                            title = stringResource(R.string.settings_theme),
                            summary = stringResource(R.string.settings_theme_summary),
                            icon = Icons.Filled.Palette,
                            onClick = actions.onOpenTheme,
                        )
                    }
                    item {
                        FolkSwitchPreference(
                            title = stringResource(R.string.settings_home_show_full_status),
                            summary = stringResource(R.string.settings_home_show_full_status_summary),
                            icon = Icons.Filled.Info,
                            checked = uiState.showFullStatus,
                            onCheckedChange = actions.onSetShowFullStatus,
                        )
                    }
                    item {
                        FolkSwitchPreference(
                            title = stringResource(R.string.home_device_model),
                            icon = Icons.Filled.PhoneAndroid,
                            checked = uiState.showHomeDeviceModel,
                            onCheckedChange = actions.onSetShowHomeDeviceModel,
                        )
                    }
                    item {
                        FolkSwitchPreference(
                            title = stringResource(R.string.home_fingerprint),
                            icon = Icons.Filled.Fingerprint,
                            checked = uiState.showHomeFingerprint,
                            onCheckedChange = actions.onSetShowHomeFingerprint,
                        )
                    }
                    item {
                        FolkSwitchPreference(
                            title = stringResource(R.string.home_selinux_status),
                            icon = Icons.Filled.Security,
                            checked = uiState.showHomeSelinux,
                            onCheckedChange = actions.onSetShowHomeSelinux,
                        )
                    }
                    item {
                        FolkSwitchPreference(
                            title = stringResource(R.string.home_seccomp_status),
                            icon = Icons.Filled.Shield,
                            checked = uiState.showHomeSeccomp,
                            onCheckedChange = actions.onSetShowHomeSeccomp,
                        )
                    }
                }
            }

            // SU behaviour: what the kernel lets a caller do with su itself.
            item {
                FolkSettingsSectionGroup(title = stringResource(R.string.settings_group_su_behavior)) {
                    item(visible = ksuValid) {
                        val suSummary = when (uiState.suCompatStatus) {
                            "unsupported" -> stringResource(R.string.feature_status_unsupported_summary)
                            "managed" -> stringResource(R.string.feature_status_managed_summary)
                            else -> stringResource(R.string.settings_sucompat_summary)
                        }
                        val suModes = listOf(
                            stringResource(R.string.settings_mode_enable_by_default),
                            stringResource(R.string.settings_mode_disable_until_reboot),
                            stringResource(R.string.settings_mode_disable_always),
                        )
                        FolkChoicePreference(
                            title = stringResource(R.string.settings_sucompat),
                            summary = suSummary,
                            icon = Icons.Filled.AdminPanelSettings,
                            options = suModes,
                            selectedIndex = uiState.suCompatMode,
                            enabled = uiState.suCompatStatus == "supported",
                            onSelect = actions.onSetSuCompatMode,
                        )
                    }
                    item(visible = ksuValid) {
                        val shellSuSummary = when (uiState.shellSuAdbOnlyStatus) {
                            "unsupported" -> stringResource(R.string.feature_status_unsupported_summary)
                            "managed" -> stringResource(R.string.feature_status_managed_summary)
                            else -> stringResource(R.string.settings_shell_su_adb_only_summary)
                        }
                        FolkSwitchPreference(
                            title = stringResource(R.string.settings_shell_su_adb_only),
                            summary = shellSuSummary,
                            icon = Icons.Filled.AdminPanelSettings,
                            enabled = uiState.shellSuAdbOnlyStatus == "supported",
                            checked = uiState.isShellSuAdbOnlyEnabled,
                            onCheckedChange = actions.onSetShellSuAdbOnly,
                        )
                    }
                    item(visible = ksuValid) {
                        // Not a preference: its setter enables the magica boot receiver, which
                        // is what re-applies root after a reboot in jailbreak mode.
                        FolkSwitchPreference(
                            title = stringResource(R.string.settings_auto_jailbreak),
                            summary = stringResource(R.string.settings_auto_jailbreak_summary),
                            icon = Icons.Filled.FlashOn,
                            enabled = uiState.isLateLoadMode,
                            checked = uiState.autoJailbreak,
                            onCheckedChange = actions.onSetAutoJailbreak,
                        )
                    }
                }
            }

            // Kernel configuration: how modules behave inside the kernel, and which extra
            // signatures it accepts.
            item {
                FolkSettingsSectionGroup(title = stringResource(R.string.settings_group_kernel)) {
                    item(visible = ksuValid) {
                        val umountSummary = when (uiState.kernelUmountStatus) {
                            "unsupported" -> stringResource(R.string.feature_status_unsupported_summary)
                            "managed" -> stringResource(R.string.feature_status_managed_summary)
                            else -> stringResource(R.string.settings_kernel_umount_summary)
                        }
                        FolkSwitchPreference(
                            title = stringResource(R.string.settings_kernel_umount),
                            summary = umountSummary,
                            icon = Icons.Filled.LayersClear,
                            enabled = uiState.kernelUmountStatus == "supported",
                            checked = uiState.isKernelUmountEnabled,
                            onCheckedChange = actions.onSetKernelUmountEnabled,
                        )
                    }
                    item(visible = ksuValid) {
                        val selinuxHideSummary = when (uiState.selinuxHideStatus) {
                            "unsupported" -> stringResource(R.string.feature_status_unsupported_summary)
                            "managed" -> stringResource(R.string.feature_status_managed_summary)
                            else -> stringResource(R.string.settings_selinux_hide_summary)
                        }
                        FolkSwitchPreference(
                            title = stringResource(R.string.settings_selinux_hide),
                            summary = selinuxHideSummary,
                            icon = Icons.Filled.Security,
                            enabled = uiState.selinuxHideStatus == "supported",
                            checked = uiState.isSelinuxHideEnabled,
                            onCheckedChange = actions.onSetSelinuxHideEnabled,
                        )
                    }
                    item(visible = ksuValid) {
                        FolkSwitchPreference(
                            title = stringResource(R.string.settings_umount_modules_default),
                            summary = stringResource(R.string.settings_umount_modules_default_summary),
                            icon = Icons.AutoMirrored.Filled.Rule,
                            checked = uiState.isDefaultUmountModules,
                            onCheckedChange = actions.onSetDefaultUmountModules,
                        )
                    }
                    item(visible = ksuValid) {
                        FolkSwitchPreference(
                            title = stringResource(R.string.settings_soft_reboot),
                            summary = stringResource(R.string.settings_soft_reboot_summary),
                            icon = Icons.Filled.RestartAlt,
                            enabled = !uiState.isLateLoadMode,
                            checked = uiState.isLateLoadMode || uiState.useSoftReboot,
                            onCheckedChange = actions.onSetUseSoftReboot,
                        )
                    }
                    item(visible = isSusfsSupported) {
                        FolkNavigationPreference(
                            title = stringResource(R.string.susfs_config_title),
                            summary = stringResource(R.string.susfs_config_summary),
                            icon = Icons.Filled.Fence,
                            onClick = actions.onOpenSusfsConfig,
                        )
                    }
                    item(visible = ksuValid) {
                        FolkNavigationPreference(
                            title = stringResource(R.string.dynamic_manager),
                            summary = stringResource(R.string.dynamic_manager_summary),
                            icon = Icons.Filled.AdminPanelSettings,
                            onClick = actions.onOpenDynamicManager,
                        )
                    }
                }
            }

            // Configuration and tools: the pages that carry data rather than a switch.
            item {
                FolkSettingsSectionGroup(title = stringResource(R.string.settings_group_tools)) {
                    item(visible = ksuValid) {
                        FolkNavigationPreference(
                            title = stringResource(R.string.settings_profile_template),
                            summary = stringResource(R.string.settings_profile_template_summary),
                            icon = Icons.Filled.Description,
                            onClick = actions.onOpenProfileTemplate,
                        )
                    }
                    item(visible = ksuValid) {
                        FolkNavigationPreference(
                            title = stringResource(R.string.settings_tools),
                            summary = stringResource(R.string.settings_tools_summary),
                            icon = Icons.Filled.Fence,
                            onClick = actions.onOpenTools,
                        )
                    }
                    item(visible = ksuValid) {
                        FolkSwitchPreference(
                            title = stringResource(R.string.settings_info_copy),
                            summary = stringResource(R.string.settings_info_copy_summary),
                            icon = Icons.Filled.ContentCopy,
                            checked = uiState.enableInfoCopy,
                            onCheckedChange = actions.onSetEnableInfoCopy,
                        )
                    }
                }
            }

            // Debugging: the surfaces that expose the daemon or the WebUI.
            item {
                FolkSettingsSectionGroup(title = stringResource(R.string.settings_group_debug)) {
                    item(visible = ksuValid) {
                        val adbRootSummary = when (uiState.adbRootStatus) {
                            "unsupported" -> stringResource(R.string.feature_status_unsupported_summary)
                            "managed" -> stringResource(R.string.feature_status_managed_summary)
                            else -> stringResource(R.string.settings_adb_root_summary)
                        }
                        FolkSwitchPreference(
                            title = stringResource(R.string.settings_adb_root),
                            summary = adbRootSummary,
                            icon = Icons.Filled.Adb,
                            enabled = uiState.adbRootStatus == "supported",
                            checked = uiState.isAdbRootEnabled,
                            onCheckedChange = actions.onSetAdbRootEnabled,
                        )
                    }
                    item(visible = ksuValid) {
                        val sulogSummary = when (uiState.sulogStatus) {
                            "unsupported" -> stringResource(R.string.feature_status_unsupported_summary)
                            "managed" -> stringResource(R.string.feature_status_managed_summary)
                            else -> stringResource(R.string.settings_sulog_summary)
                        }
                        FolkSwitchPreference(
                            title = stringResource(R.string.settings_sulog),
                            summary = sulogSummary,
                            icon = Icons.AutoMirrored.Filled.Article,
                            enabled = uiState.sulogStatus == "supported",
                            checked = uiState.isSulogEnabled,
                            onCheckedChange = actions.onSetSulogEnabled,
                        )
                    }
                    item(visible = ksuValid) {
                        FolkSwitchPreference(
                            title = stringResource(R.string.enable_web_debugging),
                            summary = stringResource(R.string.enable_web_debugging_summary),
                            icon = Icons.Filled.DeveloperMode,
                            checked = uiState.enableWebDebugging,
                            onCheckedChange = actions.onSetEnableWebDebugging,
                        )
                    }
                }
            }

            // Updates: what is checked, and how an install behaves when it finishes.
            item {
                FolkSettingsSectionGroup(title = stringResource(R.string.settings_group_update)) {
                    item(visible = ksuValid) {
                        FolkSwitchPreference(
                            title = stringResource(R.string.settings_module_check_update),
                            summary = stringResource(R.string.settings_check_update_summary),
                            icon = Icons.Filled.SystemUpdateAlt,
                            checked = uiState.checkModuleUpdate,
                            onCheckedChange = actions.onSetCheckModuleUpdate,
                        )
                    }
                    item {
                        FolkValuePreference(
                            title = stringResource(R.string.settings_manager_check_update),
                            summary = stringResource(R.string.settings_manager_check_update_summary),
                            icon = Icons.Rounded.SystemUpdate,
                            onClick = {
                                if (checking) return@FolkValuePreference
                                checking = true
                                scope.launch {
                                    val result = ManagerUpdateChecker.check()
                                    checking = false
                                    result
                                        .onSuccess { found ->
                                            if (found != null) {
                                                update = found
                                            } else {
                                                snackBarHost.showSnackbar(
                                                    context.getString(
                                                        R.string.settings_manager_update_none,
                                                    ),
                                                )
                                            }
                                        }
                                        .onFailure {
                                            snackBarHost.showSnackbar(
                                                context.getString(
                                                    R.string.settings_manager_update_failed,
                                                ),
                                            )
                                        }
                                }
                            },
                        )
                    }
                    item(visible = ksuValid) {
                        FolkSwitchPreference(
                            title = stringResource(R.string.settings_module_install_confirm),
                            summary = stringResource(R.string.settings_module_install_confirm_summary),
                            icon = Icons.Filled.Description,
                            checked = uiState.moduleInstallConfirm,
                            onCheckedChange = actions.onSetModuleInstallConfirm,
                        )
                    }
                }
            }

            // About: diagnostics, and the one destructive action kept at the very end.
            item {
                FolkSettingsSectionGroup(title = stringResource(R.string.about)) {
                    item {
                        FolkNavigationPreference(
                            title = stringResource(R.string.send_log),
                            icon = Icons.Filled.BugReport,
                            onClick = { showBottomSheet = true },
                        )
                    }
                    item {
                        FolkNavigationPreference(
                            title = stringResource(R.string.about),
                            icon = Icons.Filled.Info,
                            onClick = actions.onOpenAbout,
                        )
                    }
                    item(visible = uiState.isLkmMode) {
                        FolkNavigationPreference(
                            title = stringResource(R.string.settings_uninstall),
                            icon = Icons.Filled.Delete,
                            enabled = !uiState.isLateLoadMode,
                            onClick = { showUninstallDialog.value = true },
                        )
                    }
                }
            }

            item { Spacer(Modifier.height(8.dp)) }
        }

        if (showBottomSheet) {
            FolkSendLogSheet(
                onDismiss = { showBottomSheet = false },
                snackbarHostState = snackBarHost,
            )
        }
    }
}
