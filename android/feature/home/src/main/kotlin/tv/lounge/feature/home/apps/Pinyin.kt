package tv.lounge.feature.home.apps

import android.content.res.Resources
import android.icu.text.AlphabeticIndex
import android.util.Log
import tv.lounge.design.Language
import tv.lounge.feature.home.namesLanguage
import tv.lounge.feature.home.search.plain
import java.util.Locale
import java.util.concurrent.ConcurrentHashMap

/** Makes the order of Chinese names ready where the texts of [resources] use it. Called off the main thread. */
fun warmNameOrder(resources: Resources) {
    if (Pinyin.orders(namesLanguage(resources))) Pinyin.warmUp()
}

/** The Latin letters that Chinese names are filed under and found by, each the first of a character's pinyin. */
internal val Pinyin = PinyinInitials { AlphabeticIndex<Unit>(Locale.SIMPLIFIED_CHINESE).buildImmutableIndex() }

/** [Pinyin] over the readings that [build] loads. Where they do not load, no language goes by pinyin. */
internal class PinyinInitials(build: () -> AlphabeticIndex.ImmutableIndex<Unit>) {
    private val index by lazy { runCatching(build).onFailure { Log.w("Lounge", "the readings of Chinese names did not load", it) }.getOrNull() }
    private val known = ConcurrentHashMap<Int, Char>()

    /** Words in app names that have a character read otherwise than by itself, with the initials they are read by. */
    private val words = mapOf(
        "音乐" to "YY", "重庆" to "CQ", "银行" to "YH", "排行" to "PH", "成长" to "CZ", "家长" to "JZ",
        "空调" to "KT", "厦门" to "XM", "西藏" to "XZ", "会计" to "KJ", "弹幕" to "DM", "效率" to "XL",
    )

    /** Loads the readings, which takes a moment, so that the first list in this order does not wait for them. */
    fun warmUp() {
        initial('中'.code)
    }

    /** The letter [name] files under, or null where it does not start with a Chinese character that has one. */
    fun letterOf(name: String): Char? = wordAt(name, 0)?.value?.first() ?: initial(name.codePointAt(0))

    private fun wordAt(name: String, at: Int): Map.Entry<String, String>? = words.entries.firstOrNull { name.startsWith(it.key, at) }

    /** Whether names in [language] go by pinyin, as they do in simplified Chinese. */
    fun orders(language: Locale): Boolean = language.language == "zh" && !Language.isTraditionalChinese(language) && index != null

    /** The capital that starts the pinyin of [letter], or null for one that is no Chinese character or has none. */
    private fun initial(letter: Int): Char? {
        val index = index ?: return null
        if (Character.UnicodeScript.of(letter) != Character.UnicodeScript.HAN) return null
        val filed = known.getOrPut(letter) { index.getBucket(index.getBucketIndex(String(Character.toChars(letter)))).label.singleOrNull() ?: '#' }
        return filed.takeIf { it in 'A'..'Z' }
    }

    /** [name] as someone types it by its initials: "爱奇艺" is "aqy". Null without a Chinese character. */
    fun initials(name: String): String? {
        var chinese = false
        val typed = StringBuilder()
        val text = plain(name)
        var at = 0
        while (at < text.length) {
            val word = wordAt(text, at)
            val letter = text.codePointAt(at)
            val read = word?.value ?: initial(letter)?.toString()
            if (read != null) {
                chinese = true
                typed.append(read.lowercase())
            } else if (Character.isLetterOrDigit(letter)) {
                typed.appendCodePoint(letter)
            }
            at += word?.key?.length ?: Character.charCount(letter)
        }
        return if (chinese) typed.toString() else null
    }

    /** What was typed, as [initials] start with it, or null for a single letter, which is too little to go by. */
    fun typed(words: List<String>): String? = words.joinToString("").takeIf { it.length > 1 }
}
