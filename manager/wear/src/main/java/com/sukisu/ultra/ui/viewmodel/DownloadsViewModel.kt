package com.sukisu.ultra.ui.viewmodel

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import com.sukisu.ultra.domain.model.DownloadState
import com.sukisu.ultra.domain.model.DownloadStatus
import com.sukisu.ultra.domain.usecase.EnqueueDownloadUseCase
import com.sukisu.ultra.domain.usecase.ObserveDownloadsUseCase
import com.sukisu.ultra.domain.usecase.RemoveDownloadUseCase

class DownloadsViewModel(
    observe: ObserveDownloadsUseCase,
    private val removeDownload: RemoveDownloadUseCase,
    private val enqueueDownload: EnqueueDownloadUseCase,
) : ViewModel() {
    val downloads = observe().map { tasks -> tasks.filter { it.fileName.endsWith(".zip", ignoreCase = true) }.sortedByDescending { it.id } }
        .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5000), emptyList())

    fun retry(download: DownloadState): Int? = if (download.status == DownloadStatus.FAILED) enqueueDownload(download.url, download.fileName, download.expected, download.module) else null

    fun remove(id: Int) = removeDownload(id)

    fun clear() = downloads.value.forEach { removeDownload(it.id) }
}
