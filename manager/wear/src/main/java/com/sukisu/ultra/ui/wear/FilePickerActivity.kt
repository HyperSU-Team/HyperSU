package com.sukisu.ultra.ui.wear

import android.content.Intent
import android.os.Bundle
import androidx.activity.compose.setContent
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.wear.compose.material3.AppScaffold
import androidx.wear.compose.material3.MaterialTheme
import com.sukisu.ultra.data.file.FileProvider
import com.sukisu.ultra.ui.wear.component.TimeText
import com.sukisu.ultra.ui.wear.screen.file.FilePage
import com.sukisu.ultra.wear.R

class FilePickerActivity : BaseActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val saving = intent.action == Intent.ACTION_CREATE_DOCUMENT
        val mimeTypes = intent.getStringArrayExtra(Intent.EXTRA_MIME_TYPES)?.takeIf { it.isNotEmpty() }?.toList()
            ?: listOf(intent.type ?: "*/*")
        val name = intent.getStringExtra(Intent.EXTRA_TITLE).orEmpty()
        setContent {
            ManagerTheme {
                AppScaffold(
                    timeText = { TimeText(stringResource(R.string.wear_picker_mode)) },
                    containerColor = Color.Transparent,
                    contentColor = MaterialTheme.colorScheme.onSurface,
                ) {
                    FilePage(mimeTypes, saving, name, onBack = { finish() }) { uri ->
                        setResult(RESULT_OK, Intent().setData(uri))
                        finish()
                    }
                }
            }
        }
    }
}
