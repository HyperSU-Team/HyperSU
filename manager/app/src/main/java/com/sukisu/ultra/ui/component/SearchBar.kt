package com.sukisu.ultra.ui.component

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp
import com.sukisu.ultra.ui.component.folk.folkDefaultAppBarColors
import com.sukisu.ultra.R
import androidx.compose.ui.res.stringResource
import com.sukisu.ultra.ui.theme.tokens.FolkShape

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SearchAppBar(
    title: @Composable () -> Unit,
    searchText: String,
    onSearchTextChange: (String) -> Unit,
    onClearClick: () -> Unit,
    onBackClick: (() -> Unit)? = null,
    onConfirm: (() -> Unit)? = null,
    dropdownContent: @Composable (() -> Unit)? = null,
    leadingActions: @Composable (() -> Unit)? = null,
    trailingActions: @Composable (() -> Unit)? = null,
    startInSearchMode: Boolean = false,
) {
    val keyboardController = LocalSoftwareKeyboardController.current
    val focusRequester = remember { FocusRequester() }
    var onSearch by rememberSaveable { mutableStateOf(startInSearchMode) }

    // 用 TextFieldValue 管理文本+光标，避免导航返回后光标跳到开头。
    //
    // 必须是 rememberSaveable：旋转、切语言或「不保留活动」都会重建这个栏，用 remember 存的
    // 值会被丢掉，只剩光标跑到末尾、选区丢失。也不能按 `searchText` 作 key —— 那样每次击键都
    // 重跑初始化，光标每次都被甩到末尾。恢复只是填回一个值，不会触发一次新搜索。
    var textFieldValue by rememberSaveable(stateSaver = TextFieldValue.Saver) {
        mutableStateOf(TextFieldValue(searchText, TextRange(searchText.length)))
    }
    LaunchedEffect(searchText) {
        if (textFieldValue.text != searchText) {
            textFieldValue = TextFieldValue(searchText, TextRange(searchText.length))
        }
    }

    // The field is composed inside an AnimatedVisibility, so the frame that flips `onSearch`
    // composes it but has not placed it yet: a request issued from that frame reaches an
    // unattached node and throws "FocusRequester is not initialized". Waiting one frame lets the
    // enter animation lay the field out first. Keyed on the mode, the effect asks exactly once per
    // open (only while the field is up), so repeated toggling asks again and an unrelated
    // recomposition never re-requests. Each bar owns its own requester, so several on screen at
    // once cannot fight over one.
    LaunchedEffect(onSearch) {
        if (!onSearch) return@LaunchedEffect
        withFrameNanos { }
        focusRequester.requestFocus()
    }

    BackHandler(
        enabled = onSearch,
        onBack = {
            keyboardController?.hide()
            onClearClick()
            onSearch = !onSearch
        }
    )

    DisposableEffect(Unit) {
        onDispose {
            keyboardController?.hide()
        }
    }

    TopAppBar(
        colors = folkDefaultAppBarColors(),
        title = {
            Box {
                AnimatedVisibility(
                    modifier = Modifier.align(Alignment.CenterStart),
                    visible = !onSearch,
                    enter = fadeIn(MaterialTheme.motionScheme.defaultEffectsSpec()),
                    exit = fadeOut(MaterialTheme.motionScheme.fastEffectsSpec()),
                    content = { title() }
                )

                AnimatedVisibility(
                    visible = onSearch,
                    enter = fadeIn(MaterialTheme.motionScheme.defaultEffectsSpec()),
                    exit = fadeOut(MaterialTheme.motionScheme.fastEffectsSpec())
                ) {
                    val searchFieldColors = TextFieldDefaults.colors(
                        focusedContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                        unfocusedContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                        focusedIndicatorColor = Color.Transparent,
                        unfocusedIndicatorColor = Color.Transparent,
                    )
                    TextField(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(
                                top = 2.dp,
                                bottom = 2.dp,
                                end = if (onBackClick != null) 0.dp else 16.dp
                            )
                            .focusRequester(focusRequester)
                            .onFocusChanged { focusState ->
                                if (focusState.isFocused) onSearch = true
                            },
                        value = textFieldValue,
                        onValueChange = { newValue ->
                            textFieldValue = newValue
                            onSearchTextChange(newValue.text)
                        },
                        shape = FolkShape.CornerFull,
                        colors = searchFieldColors,
                        leadingIcon = {
                            Icon(Icons.Filled.Search, contentDescription = null)
                        },
                        placeholder = { Text(stringResource(R.string.core_action_search)) },
                        trailingIcon = {
                            IconButton(
                                onClick = {
                                    onSearch = false
                                    keyboardController?.hide()
                                    onClearClick()
                                },
                                content = { Icon(Icons.Filled.Close, stringResource(R.string.core_action_clear)) }
                            )
                        },
                        maxLines = 1,
                        singleLine = true,
                        keyboardOptions = KeyboardOptions(
                            keyboardType = KeyboardType.Text,
                            imeAction = ImeAction.Search
                        ),
                        keyboardActions = KeyboardActions {
                            defaultKeyboardAction(ImeAction.Search)
                            keyboardController?.hide()
                            onConfirm?.invoke()
                        },
                    )
                }
            }
        },
        navigationIcon = {
            if (onBackClick != null) {
                IconButton(
                    onClick = onBackClick,
                    content = { Icon(Icons.AutoMirrored.Outlined.ArrowBack, stringResource(R.string.core_action_back)) }
                )
            }
        },
        actions = {
            AnimatedVisibility(
                visible = !onSearch
            ) {
                androidx.compose.foundation.layout.Row(
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    leadingActions?.invoke()
                    IconButton(
                        onClick = { onSearch = true },
                        content = { Icon(Icons.Filled.Search, stringResource(R.string.core_action_search)) }
                    )
                }
            }

            dropdownContent?.invoke()
            trailingActions?.invoke()

        }
    )
}

@Preview
@Composable
private fun SearchAppBarPreview() {
    var searchText by remember { mutableStateOf("") }
    SearchAppBar(
        title = { Text("Search text") },
        searchText = searchText,
        onSearchTextChange = { searchText = it },
        onClearClick = { searchText = "" }
    )
}
