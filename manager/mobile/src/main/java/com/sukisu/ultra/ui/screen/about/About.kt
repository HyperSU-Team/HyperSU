package com.sukisu.ultra.ui.screen.about

import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.twotone.Code
import androidx.compose.material.icons.twotone.Copyright
import androidx.compose.material.icons.twotone.Group
import androidx.compose.material.icons.twotone.Info
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ProvideTextStyle
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.rememberTopAppBarState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.fromHtml
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import com.google.accompanist.drawablepainter.rememberDrawablePainter
import com.sukisu.ultra.BuildConfig
import com.sukisu.ultra.R
import com.sukisu.ultra.ui.component.AppTopAppBar
import com.sukisu.ultra.ui.component.WarningCard
import com.sukisu.ultra.ui.component.settings.AppBackButton
import com.sukisu.ultra.ui.component.settings.SegmentedColumn
import com.sukisu.ultra.ui.component.settings.SettingsJumpPageWidget
import com.sukisu.ultra.ui.navigation.LocalNavigator
import com.sukisu.ultra.ui.navigation.Navigator
import com.sukisu.ultra.ui.navigation.Route
import com.sukisu.ultra.ui.theme.CardConfig
import com.sukisu.ultra.ui.theme.ScreenEdgePadding
import com.sukisu.ultra.ui.theme.ThemeConfig
import com.sukisu.ultra.ui.theme.blurEffect
import com.sukisu.ultra.ui.theme.blurSource
import com.sukisu.ultra.ui.theme.renderBackgroundBlur
import com.sukisu.ultra.ui.util.adaptiveScaffoldWindowInsets
import org.koin.compose.koinInject

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun AboutScreen() {
    val cardConfig: CardConfig = koinInject()
    val navigator = LocalNavigator.current
    val scrollBehavior = TopAppBarDefaults.exitUntilCollapsedScrollBehavior(
        rememberTopAppBarState(
            initialHeightOffset = -154f,
            initialHeightOffsetLimit = -154f,
        ),
    )

    Scaffold(
        contentWindowInsets = adaptiveScaffoldWindowInsets(),
        topBar = {
            AppTopAppBar(
                title = {
                    Text(text = stringResource(id = R.string.about))
                },
                scrollBehavior = scrollBehavior,
                navigationIcon = {
                    AppBackButton(
                        onClick = {
                            navigator.pop()
                        },
                    )
                },
            )
        },
        contentColor = MaterialTheme.colorScheme.onSurface,
        containerColor = Color.Transparent,
    ) { innerPadding ->
        val uriHandler = LocalUriHandler.current

        LazyColumn(
            modifier = Modifier
                .fillMaxSize()
                .nestedScroll(scrollBehavior.nestedScrollConnection)
                .blurSource(),
        ) {
            item {
                Spacer(modifier = Modifier.height(innerPadding.calculateTopPadding()))
            }

            item {
                Box(
                    modifier = Modifier
                        .padding(horizontal = ScreenEdgePadding)
                        .padding(top = 8.dp, bottom = 12.dp),
                ) {
                    StatusCard()
                }
            }

            item {
                WarningCard(
                    modifier = Modifier
                        .padding(horizontal = ScreenEdgePadding)
                        .padding(top = 8.dp, bottom = 12.dp),
                    color = MaterialTheme.colorScheme.secondaryContainer,
                    message = AnnotatedString.fromHtml(
                        htmlString = stringResource(
                            id = R.string.about_app_icon,
                            "<b><a href=\"https://github.com/OukaroMF\">OukaroMF</a></b>",
                        ),
                        linkStyles = TextLinkStyles(
                            style = SpanStyle(
                                color = MaterialTheme.colorScheme.primary,
                                textDecoration = TextDecoration.Underline,
                            ),
                            pressedStyle = SpanStyle(
                                color = MaterialTheme.colorScheme.primary,
                                background = MaterialTheme.colorScheme.secondaryContainer,
                                textDecoration = TextDecoration.Underline,
                            ),
                        ),
                    ),
                    icon = {
                        Icon(
                            imageVector = Icons.TwoTone.Info,
                            contentDescription = null,
                            modifier = Modifier.size(18.dp),
                        )
                    },
                )
            }

            item {
                SegmentedColumn(
                    title = stringResource(R.string.about),
                ) {
                    item {
                        SettingsJumpPageWidget(
                            icon = Icons.TwoTone.Code,
                            title = stringResource(R.string.get_source_code),
                            description = stringResource(R.string.get_source_code_detail),
                            onClick = { uriHandler.openUri("https://github.com/HyperSU-Team/HyperSU") },
                        )
                    }
                    item {
                        SettingsJumpPageWidget(
                            icon = Icons.TwoTone.Group,
                            title = stringResource(R.string.join_telegram_group),
                            description = stringResource(R.string.join_telegram_group_detail),
                            onClick = { uriHandler.openUri("https://qun.qq.com/universal-share/share?ac=1&authKey=8hQdPwdedWVxmI7Oj12BDYlwHUIgehcpvzVycp3bd%2FNRg2zlRbtnJiaTPr%2FX0lNG&busi_data=eyJncm91cENvZGUiOiIxMTIxOTA4NjQxIiwidG9rZW4iOiJlbmVBSnBhWjNnWFRvUm5IbHNsK08vaDVndTBuTGc5Qy9Uazl5aW5nUi9ydXhDQUFzcmd6bVpkb0dUd1NDSVVrIiwidWluIjoiMjQxNTgzMTk0NiJ9&data=an4ho15SknABma67muFTwUOjtktp1ndORbPazI0j-BJaTsapc52ZYjEZpO3sAtz48dJeuiZjioJx7NlAaIqsiw&svctype=4&tempid=h5_group_info") },
                        )
                    }
                    item {
                        SettingsJumpPageWidget(
                            icon = Icons.TwoTone.Copyright,
                            title = stringResource(R.string.open_source_license),
                            description = stringResource(R.string.open_source_license_settings_description),
                            onClick = {
                                navigator.push(Route.OpenSourceLicense)
                            },
                        )
                    }
                }
            }

            item {
                Spacer(modifier = Modifier.height(innerPadding.calculateBottomPadding()))
            }
        }
    }
}

@Preview
@Composable
private fun AboutScreenPreview() {
    CompositionLocalProvider(
        LocalNavigator provides Navigator(Route.About),
    ) {
        Surface(
            color = MaterialTheme.colorScheme.surfaceContainer,
        ) {
            AboutScreen()
        }
    }
}

@Composable
private fun StatusCard() {
    val themeConfig: ThemeConfig = koinInject()
    val cardConfig: CardConfig = koinInject()
    Surface(
        modifier = Modifier
            .clip(RoundedCornerShape(16.dp))
            .renderBackgroundBlur(),
        color =
            if (themeConfig.isEnableBlurExp) {
                Color.Transparent
            } else {
                MaterialTheme.colorScheme.primaryContainer.copy(cardConfig.cardAlpha)
            },
        shape = RoundedCornerShape(16.dp),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(vertical = 24.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            CompositionLocalProvider(LocalContentColor provides MaterialTheme.colorScheme.secondary) {
                Box(modifier = Modifier.align(Alignment.CenterHorizontally)) {
                    Image(
                        modifier = Modifier
                            .size(56.dp)
                            .clip(RoundedCornerShape(16.dp)),
                        painter = rememberDrawablePainter(
                            drawable = ContextCompat.getDrawable(
                                LocalContext.current,
                                R.mipmap.ic_launcher,
                            ),
                        ),
                        contentDescription = stringResource(id = R.string.app_name),
                    )
                }
            }
            ProvideTextStyle(value = MaterialTheme.typography.titleLarge) {
                Box(modifier = Modifier.align(Alignment.CenterHorizontally)) {
                    Text(
                        modifier = Modifier,
                        text = stringResource(id = R.string.app_name),
                        style = MaterialTheme.typography.titleMedium,
                    )
                }
            }
            Box {
                Column(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    Text(
                        text = "${BuildConfig.VERSION_NAME} (${BuildConfig.VERSION_CODE})",
                        style = MaterialTheme.typography.bodyMedium,
                    )
                }
            }
        }
    }
}
