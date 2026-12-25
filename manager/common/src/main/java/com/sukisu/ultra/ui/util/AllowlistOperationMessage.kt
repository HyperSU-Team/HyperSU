package com.sukisu.ultra.ui.util

import android.content.Context
import com.sukisu.ultra.R
import com.sukisu.ultra.domain.model.AllowlistOperationResult
import com.sukisu.ultra.ui.viewmodel.SuperUserUiEvent

fun Context.allowlistOperationMessage(event: SuperUserUiEvent.AllowlistOperationFinished): String {
    val reason = when (val result = event.result) {
        AllowlistOperationResult.Success -> return getString(
            if (event.restore) R.string.allowlist_restore_success else R.string.allowlist_backup_success,
        )

        AllowlistOperationResult.InvalidFile -> getString(R.string.unknown_file)

        AllowlistOperationResult.UnsupportedVersion -> getString(R.string.home_unsupported)

        is AllowlistOperationResult.ProfileUpdateFailed -> getString(R.string.failed_to_update_app_profile, result.uid.toString())

        is AllowlistOperationResult.Failed -> result.cause?.localizedMessage ?: getString(R.string.unknown)
    }
    return getString(if (event.restore) R.string.allowlist_restore_failed else R.string.allowlist_backup_failed, reason)
}
