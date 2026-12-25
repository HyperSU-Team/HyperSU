package com.sukisu.ultra.domain.text

fun interface TextTransliterator {
    fun transliterate(value: String): String
}
