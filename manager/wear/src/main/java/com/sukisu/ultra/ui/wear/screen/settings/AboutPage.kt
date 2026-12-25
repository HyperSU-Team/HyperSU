package com.sukisu.ultra.ui.wear.screen.settings

import android.os.Build
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.MenuBook
import androidx.compose.material.icons.rounded.Code
import androidx.compose.material.icons.rounded.Copyright
import androidx.compose.material.icons.rounded.Group
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.VolunteerActivism
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.wear.compose.material3.MaterialTheme
import androidx.wear.compose.material3.Text
import com.sukisu.ultra.R
import com.sukisu.ultra.ui.component.PackageIcon
import com.sukisu.ultra.ui.component.rememberCustomDialog
import com.sukisu.ultra.ui.util.appVersionLabel
import com.sukisu.ultra.ui.wear.component.Chip
import com.sukisu.ultra.ui.wear.component.ChipEmphasis
import com.sukisu.ultra.ui.wear.component.DialogIcon
import com.sukisu.ultra.ui.wear.component.NoticeDialog
import com.sukisu.ultra.ui.wear.component.PageHeader
import com.sukisu.ultra.ui.wear.component.ScaledItem
import com.sukisu.ultra.ui.wear.component.ScreenList
import com.sukisu.ultra.ui.wear.component.groupGap
import com.sukisu.ultra.wear.R as AppR

/**
 * @author Hanhan_awa
 * @date 2026/10/1.
 */

@Composable
fun AboutDetail(onBack: () -> Unit, onOpenLink: (String) -> Unit, onLicenses: () -> Unit) {
    val context = LocalContext.current
    val projectUrl = stringResource(R.string.project_url)
    val telegramUrl = stringResource(R.string.telegram_group_url)
    val supportUrl = stringResource(R.string.home_support_url)
    val learnUrl = stringResource(R.string.home_learn_kernelsu_url)
    val copyright = rememberCustomDialog { dismiss ->
        NoticeDialog(
            visible = true,
            onDismissRequest = dismiss,
            icon = { DialogIcon(Icons.Rounded.Info) },
            title = { Text(stringResource(AppR.string.wear_icon_copyright)) },
            text = { Text(stringResource(R.string.about_app_icon, stringResource(AppR.string.wear_icon_author))) },
        )
    }
    ScreenList(onBack = onBack) { spec ->
        item { PageHeader(spec, stringResource(R.string.about)) }
        item {
            ScaledItem(transformationSpec = spec, content = {
                Column(
                    Modifier.fillMaxWidth(),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    PackageIcon(context.packageName, null, Modifier.size(80.dp))
                }
            })
        }
        item {
            ScaledItem(transformationSpec = spec, content = {
                Column(
                    Modifier.fillMaxWidth(),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(2.dp),
                ) {
                    Text(
                        stringResource(R.string.app_name),
                        style = MaterialTheme.typography.titleLarge,
                        color = MaterialTheme.colorScheme.primary,
                        fontWeight = FontWeight.W700,
                        textAlign = TextAlign.Center,
                    )
                    Text(
                        appVersionLabel(),
                        style = MaterialTheme.typography.titleSmall,
                        color = MaterialTheme.colorScheme.secondary,
                        textAlign = TextAlign.Center,
                    )
                    Text(
                        Build.MODEL,
                        modifier = Modifier.padding(top = 2.dp),
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.8f),
                        textAlign = TextAlign.Center,
                    )
                }
            })
        }
        groupGap("identity-gap")
        item {
            Chip(
                spec,
                stringResource(AppR.string.wear_icon_copyright),
                icon = Icons.Rounded.Copyright,
                onClick = copyright::show,
            )
        }
        item {
            Chip(
                spec,
                stringResource(R.string.get_source_code),
                secondaryLabel = stringResource(R.string.get_source_code_detail),
                icon = Icons.Rounded.Code,
                onClick = { onOpenLink(projectUrl) },
            )
        }
        item {
            Chip(
                spec,
                stringResource(R.string.join_telegram_group),
                secondaryLabel = stringResource(R.string.join_telegram_group_detail),
                icon = Icons.Rounded.Group,
                onClick = { onOpenLink(telegramUrl) },
            )
        }
        item {
            Chip(
                spec,
                stringResource(R.string.open_source_license),
                secondaryLabel = stringResource(R.string.license, stringResource(AppR.string.wear_project_license)),
                icon = Icons.Rounded.Copyright,
                onClick = onLicenses,
            )
        }
        groupGap("support-gap")
        item {
            Chip(
                spec,
                stringResource(R.string.home_support_title),
                icon = Icons.Rounded.VolunteerActivism,
                emphasis = ChipEmphasis.MEDIUM,
                onClick = { onOpenLink(supportUrl) },
            )
        }
        item {
            Chip(
                spec,
                stringResource(R.string.home_learn_kernelsu),
                icon = Icons.AutoMirrored.Rounded.MenuBook,
                emphasis = ChipEmphasis.MEDIUM,
                onClick = { onOpenLink(learnUrl) },
            )
        }
    }
}
