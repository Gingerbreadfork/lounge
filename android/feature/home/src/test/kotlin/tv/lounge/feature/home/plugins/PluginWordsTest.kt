package tv.lounge.feature.home.plugins

import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import tv.lounge.core.PluginSettingInfo
import tv.lounge.core.PluginSettingOption
import tv.lounge.feature.home.about.shown
import tv.lounge.feature.home.tv.label

@RunWith(RobolectricTestRunner::class)
class PluginWordsTest {
    private val resources get() = RuntimeEnvironment.getApplication().resources

    @Test
    fun longHelpKeepsItsFirstSentenceAndPointsToThePhone() {
        assertEquals(
            "Your server's address, such as http://192.168.0.20:8096. Your phone shows the full steps.",
            shortHelp(resources, "Your server's address, such as http://192.168.0.20:8096. Find it in the dashboard under Networking, then copy the local address shown there, port and all, and paste it here from the phone."),
        )
        for ((first, next) in listOf("Адрес сервера." to "Его", "Введите адрес!" to "Åber", "Adresse des Servers." to "Öffnen", "Адрес сервера?" to "«Сеть»")) {
            assertEquals("$first Your phone shows the full steps.", shortHelp(resources, "$first $next " + "слово ".repeat(30)))
        }
        // A small letter after a stop goes on with the sentence, as after "т. е.".
        assertEquals("Адрес, т. е. имя. Your phone shows the full steps.", shortHelp(resources, "Адрес, т. е. имя. Затем " + "слово ".repeat(30)))
        // German opens a quote after an abbreviation too, so its „ starts no sentence.
        assertEquals("Der Name des Raums bzw. „Wohnzimmer“, wenn er keinen hat. Your phone shows the full steps.", shortHelp(resources, "Der Name des Raums bzw. „Wohnzimmer“, wenn er keinen hat. Danach " + "wort ".repeat(30)))
        // Chinese sets no space after a sentence, and half as many characters fill the lines.
        assertEquals("填写服务器地址。 Your phone shows the full steps.", shortHelp(resources, "填写服务器地址。" + "地址".repeat(40)))
        assertEquals("选择“网络。” Your phone shows the full steps.", shortHelp(resources, "选择“网络。”" + "地址".repeat(40)))
        assertEquals("填写服务器地址。" + "地址".repeat(30), shortHelp(resources, "填写服务器地址。" + "地址".repeat(30)))
        // Help short enough to read whole stays whole.
        assertEquals(
            "Add the region after a comma when the name is shared, as in Portland, Maine. Coordinates work too, as in 45.76, 4.84.",
            shortHelp(resources, "Add the region after a comma when the name is shared, as in Portland, Maine. Coordinates work too, as in 45.76, 4.84."),
        )
        // One sentence stays as it is, and an address's own dots are not the end of one.
        assertEquals("Open plex.tv/link on your phone.", shortHelp(resources, "Open plex.tv/link on your phone."))
        assertEquals("Leave it empty to use the default", shortHelp(resources, "  Leave it empty to use the default "))
    }

    private fun setting(kind: String, value: String?, default: String?, options: List<PluginSettingOption> = emptyList(), min: Double? = null, max: Double? = null) =
        PluginSettingInfo(key = "k", label = "L", kind = kind, required = false, help = null, defaultValue = default, value = value, hasValue = value != null, options = options, min = min, max = max)

    @Test
    fun aChoiceStepsThroughItsOptionsRoundAndRound() {
        val units = listOf(PluginSettingOption("c", "Celsius"), PluginSettingOption("f", "Fahrenheit"), PluginSettingOption("k", "Kelvin"))
        val choice = setting("choice", null, "f", units)
        fun shown(held: String?) = listOf(0, 1, -1).map { steppedOption(choice, held, it)?.label }
        assertEquals(listOf("Fahrenheit", "Kelvin", "Celsius"), shown("f"))
        assertEquals(listOf("Kelvin", "Celsius", "Fahrenheit"), shown("k"))
        // Nothing held, or a value that is no longer offered, counts as the default.
        assertEquals(shown("f"), shown(null))
        assertEquals(shown("f"), shown("gone"))
        assertEquals(null, steppedOption(setting("choice", null, null), null, 1))
    }

    @Test
    fun aNumberIsKeptPlainlyAndWithinItsBounds() {
        val days = setting("number", "7", "7", min = 1.0, max = 14.0)
        assertEquals(listOf("10", "14", "1", "7", "10", "5", "7", ""), listOf(" 10 ", "99", "0", "7.0", "1e1", "+5", "soon", "").map { keptNumber(days, it, "7") })
        // Only a number as people write one counts as a number.
        assertEquals(listOf("7", "7", "7"), listOf("5d", "5f", "0x1p3").map { keptNumber(days, it, "7") })
        assertEquals("0.5", keptNumber(setting("number", null, null, min = 0.5), "0.25", ""))
        // Without bounds, and for any other kind, what was typed is what is kept.
        assertEquals("soon", keptNumber(setting("number", null, null), "soon", "7"))
        assertEquals("99", keptNumber(setting("text", null, null, min = 1.0), "99", "7"))
    }
}
