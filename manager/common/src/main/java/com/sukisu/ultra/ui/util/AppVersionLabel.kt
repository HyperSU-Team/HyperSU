package com.sukisu.ultra.ui.util

import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import com.sukisu.ultra.BuildConfig
import com.sukisu.ultra.R

@Composable
fun appVersionLabel(): String = stringResource(
    R.string.app_version,
    BuildConfig.VERSION_NAME.let { if (it.matches(Regex("[0-9a-fA-F]{40}"))) it.take(7) else it },
    BuildConfig.VERSION_CODE,
)
