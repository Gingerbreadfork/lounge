package tv.lounge.feature.home

import android.content.res.Resources
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.res.stringResource
import tv.lounge.design.R as DesignR
import java.util.Locale

/** Whether [letter] is a Chinese character, which may be a word by itself. */
internal fun isHan(letter: Int): Boolean = Character.UnicodeScript.of(letter) == Character.UnicodeScript.HAN

/**
 * Whether [letter] is a Chinese character or Japanese kana, which text may be cut between. Thai and
 * its neighbours have no spaces either, but a cut there can split a syllable.
 */
internal fun isSpaceless(letter: Int): Boolean = when (Character.UnicodeScript.of(letter)) {
    Character.UnicodeScript.HAN, Character.UnicodeScript.HIRAGANA, Character.UnicodeScript.KATAKANA -> true
    else -> false
}

/** Whether this has a letter that text may be cut beside. */
internal fun String.hasSpaceless(): Boolean = codePoints().anyMatch(::isSpaceless)

/** Whether [query] is enough to look for: two letters, or one Chinese character. */
internal fun isEnoughToFind(query: String): Boolean = query.length >= 2 || query.codePoints().anyMatch(::isHan)

/** How much of a line [text] takes, counted in Latin letters. A Chinese character is as wide as two. */
internal fun lineLength(text: String): Int = text.sumOf { if (isWide(it)) 2 else 1 }

private fun isWide(c: Char): Boolean =
    c in '\u2E80'..'\uA4CF' || c in '\uAC00'..'\uD7A3' || c in '\uF900'..'\uFAFF' || c in '\uFE30'..'\uFE4F' || c in '\uFF00'..'\uFF60'

/** [text] with full-width letters, digits, signs and spaces, as a Chinese keyboard may type them, in their usual width. */
internal fun usualWidth(text: String): String =
    if (text.none { it in '\uFF01'..'\uFF5E' || it == '\u3000' }) text
    else String(CharArray(text.length) { i -> text[i].let { if (it in '\uFF01'..'\uFF5E') it - 0xFEE0 else if (it == '\u3000') ' ' else it } })

/** Whether the language on screen is Chinese. */
internal fun inChinese(resources: Resources): Boolean = resources.getString(DesignR.string.language_tag).startsWith("zh")

/** [text] without a space between two Chinese characters, as a day and a time of day joined by one leave. */
internal fun closeUp(text: String): String {
    if (' ' !in text) return text
    val kept = StringBuilder(text.length)
    for (i in text.indices) {
        val between = text[i] == ' ' && i > 0 && i < text.lastIndex && isHan(text.codePointBefore(i)) && isHan(text.codePointAt(i + 1))
        if (!between) kept.append(text[i])
    }
    return kept.toString()
}

/** What stands between the parts of a line in the language on screen: "Lounge 1.2.5, 31 December 2026". */
internal fun comma(resources: Resources): String = if (inChinese(resources)) "，" else ", "

/** What stands between names listed one after another in the language on screen. */
internal fun nameComma(resources: Resources): String = if (inChinese(resources)) "、" else ", "

/** The full stop between two things a screen reader says one after the other. */
internal fun spokenStop(resources: Resources): String = if (inChinese(resources)) "。" else ". "

/**
 * [names] as the sentences that quote one take several. Chinese sets the quotes, so there each name
 * gets its own, by the text that joins names inside them.
 */
internal fun quotedNames(resources: Resources, names: List<String>): String =
    if (inChinese(resources)) names.reduceOrNull { said, next -> resources.getString(R.string.sheets_home_names_and, said, next) }.orEmpty()
    else spokenList(resources, names)

/** [text] with [name] out of the quotes Chinese sets around it. */
internal fun unquoted(text: String, name: String): String = text.replace("“$name”", name).replace("「$name」", name)

/** The language names are put in order by: the TV's, or for Chinese the kind that the texts on screen are in. */
internal fun namesLanguage(resources: Resources): Locale = namesLanguage(resources.configuration.locales[0], resources.getString(DesignR.string.language_tag))

private fun namesLanguage(set: Locale, shown: String): Locale = if (set.language == "zh") Locale.forLanguageTag(shown) else set

/** [namesLanguage] of the screen being drawn. */
@Composable
internal fun namesLanguage(): Locale {
    val set = LocalConfiguration.current.locales[0]
    val shown = stringResource(DesignR.string.language_tag)
    return remember(set, shown) { namesLanguage(set, shown) }
}
