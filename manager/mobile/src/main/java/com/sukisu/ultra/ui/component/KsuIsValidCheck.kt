package com.sukisu.ultra.ui.component

import androidx.compose.runtime.Composable
import com.sukisu.ultra.domain.model.KernelStatus

@Composable
inline fun KsuIsValid(
    status: KernelStatus,
    content: @Composable () -> Unit,
) {
    if (status.isFullFeatured) {
        content()
    }
}
