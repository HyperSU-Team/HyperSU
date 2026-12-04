package com.sukisu.ultra.ui.util

import android.icu.text.Transliterator

object PinyinUtil {

    // A null instance is the one failure that must not take the search down with it: without the
    // transliterator the pinyin form is simply the text itself, so a Chinese name is still matched
    // by what the user typed rather than every keystroke throwing.
    private val transliterator: Transliterator? by lazy {
        runCatching { Transliterator.getInstance("Han-Latin; Latin-ASCII; Lower") }.getOrNull()
    }

    @Synchronized
    fun toPinyin(input: String): String =
        transliterator?.transliterate(input)?.replace(" ", "") ?: input
}
