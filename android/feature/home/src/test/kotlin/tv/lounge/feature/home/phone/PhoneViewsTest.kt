package tv.lounge.feature.home.phone

import android.os.Looper
import androidx.test.core.app.ApplicationProvider
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlin.concurrent.thread
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import tv.lounge.core.DeviceTier
import tv.lounge.core.PlatformException
import tv.lounge.platform.AppNotification
import tv.lounge.platform.NotificationSource
import tv.lounge.platform.Prefs
import tv.lounge.feature.home.about.shown
import tv.lounge.feature.home.ownRoom
import tv.lounge.feature.home.kids.clock
import tv.lounge.feature.home.screensaver.ShaderStyle

/** What a paired phone is told of the TV's notifications, and what it may dismiss. */
@RunWith(RobolectricTestRunner::class)
class PhoneViewsTest {
    private val context = ApplicationProvider.getApplicationContext<android.content.Context>()
    private val prefs = Prefs(context)

    private class Posted(list: List<AppNotification>) : NotificationSource {
        override val posted: StateFlow<List<AppNotification>> = MutableStateFlow(list)
        val dismissed = mutableListOf<String>()
        var offTheMainThread = false
        override fun open(key: String) = false
        override fun press(key: String, action: Int) = false
        override fun dismiss(keys: Collection<String>) {
            if (Looper.myLooper() != Looper.getMainLooper()) offTheMainThread = true
            dismissed += keys
        }
    }

    private fun notice(key: String, dismissible: Boolean = true) =
        AppNotification(key = key, packageName = "tv.example", app = "Example", title = "Update ready", text = "Version 2", postedAt = 1_000, dismissible = dismissible, opens = false)

    @Test
    fun aDismissFromThePhoneReachesTheListOnTheMainThread() {
        runBlocking { prefs.setNotifications(true) }
        val source = Posted(listOf(notice("a")))
        val phone = PhoneNotifications(context, prefs, source, allowed = { true })
        // The phone's word comes on a thread of the core's.
        val asked = thread { runBlocking { phone.dismiss("a") } }
        while (asked.isAlive) {
            shadowOf(Looper.getMainLooper()).idle()
            Thread.sleep(5)
        }
        assertEquals(listOf("a"), source.dismissed)
        assertFalse(source.offTheMainThread)
    }

    @Test
    fun thePhoneReadsWhatTheTvShowsAndDismissesOnlyThat() = runBlocking {
        prefs.setNotifications(true)
        val source = Posted(listOf(notice("a"), notice("b", dismissible = false)))
        val phone = PhoneNotifications(context, prefs, source, allowed = { true })
        val said = JSONObject(phone.json())
        assertEquals(true, said.getBoolean("on"))
        assertEquals(listOf("a", "b"), (0 until said.getJSONArray("list").length()).map { said.getJSONArray("list").getJSONObject(it).getString("key") })
        assertEquals("Example" to "Update ready", said.getJSONArray("list").getJSONObject(0).let { it.getString("app") to it.getString("title") })

        phone.dismiss("a")
        assertEquals(listOf("a"), source.dismissed)
        // One that cannot be dismissed, and one the TV does not have, are refused in a sentence.
        for (key in listOf("b", "gone")) {
            val refused = assertThrows(PlatformException.Failed::class.java) { runBlocking { phone.dismiss(key) } }
            assertEquals("The TV no longer shows that notification.", refused.detail)
        }
        phone.dismiss(null)
        assertEquals(listOf("a", "a"), source.dismissed)
    }

    @Test
    fun aTvThatMayNotReadNotificationsOrHasThemOffShowsThePhoneNone() = runBlocking {
        val source = Posted(listOf(notice("a")))
        prefs.setNotifications(true)
        val unread = JSONObject(PhoneNotifications(context, prefs, source, allowed = { false }).json())
        assertEquals(false to 0, unread.getBoolean("on") to unread.getJSONArray("list").length())
        prefs.setNotifications(false)
        try {
            val off = JSONObject(PhoneNotifications(context, prefs, source, allowed = { true }).json())
            assertEquals(false to 0, off.getBoolean("on") to off.getJSONArray("list").length())
        } finally {
            // The store is shared by every test here, so it is put back to showing them.
            prefs.setNotifications(true)
        }
    }

    private fun settings(appsOnly: () -> Boolean = { false }, setAppsOnly: (Boolean) -> Unit = {}, clock: () -> Long = { 0L }, hasTvControls: Boolean = true, movingLight: Boolean = true, tier: DeviceTier = DeviceTier.A, tvSounds: Boolean = true) = PhoneSettings(
        context,
        prefs,
        appsOnly,
        setAppsOnly,
        scenes = { listOf(ShaderStyle(id = "lounge:silk", name = "Silk", description = null, source = "", values = emptyList(), origin = "lounge")) },
        clock = clock,
        hasTvControls = { hasTvControls },
        movingLight = { movingLight },
        tier = { tier },
        tvSounds = { tvSounds },
    )

    @Test
    fun whatLiteModeLeavesOutIsListedBesideItAsSwitches() = runBlocking {
        // A group of their own under the TV sheet's label, straight after Look.
        val groups = settings().groups()
        assertEquals(listOf("Home screen", "Look", "Left out in Lite mode", "Remote and sounds", "Sounds", "Pop-ups from your home"), groups.map { it.title })
        val left = groups[2]
        assertEquals(Prefs.LiteKeep.entries.map { it.key }, left.settings.map { it.key })
        assertTrue(left.settings.all { it.switch && it.value == "false" })
        assertEquals("Fades", left.settings.first { it.key == Prefs.LiteKeep.Fades.key }.title)
        assertFalse(groups[1].settings.any { it.key.startsWith("lite_keeps_") })

        // While Lite mode is off the group says its switches wait for it, and the phone is told so.
        assertEquals("Lite mode is off, so all of these show. They apply while it is on.", left.note)
        assertEquals(null, settings(tier = DeviceTier.C).groups()[2].note)
        assertEquals(left.note, JSONObject(settings().json()).getJSONArray("groups").getJSONObject(2).getString("note"))

        // A TV that cannot draw the moving light does not offer to keep it.
        val without = settings(movingLight = false)
        assertFalse(Prefs.LiteKeep.MovingLight.key in without.groups().flatMap { it.settings }.map { it.key })
        assertThrows(PlatformException.Failed::class.java) { runBlocking { without.set(Prefs.LiteKeep.MovingLight.key, "true") } }

        val before = prefs.exported()
        try {
            settings().set(Prefs.LiteKeep.Fades.key, "true")
            assertEquals(setOf(Prefs.LiteKeep.Fades), prefs.all.first().liteKeeps)
        } finally {
            prefs.restore(before)
        }
    }

    @Test
    fun theSoundsSheetIsAGroupOfItsOwnAfterTheRemote() = runBlocking {
        val before = prefs.exported()
        try {
            val groups = settings().groups()
            val sounds = groups[groups.size - 2]
            assertEquals("Sounds", sounds.title)
            // The sheet's rows in its order, Sounds first, and nothing of it left under Remote and sounds.
            assertFalse(groups[3].settings.any { it.key == Prefs.KEY_SOUNDS })
            assertEquals(listOf(Prefs.KEY_SOUNDS, Prefs.KEY_SOUNDS_VOLUME, "sounds_moving", "sounds_opening", "sounds_going_back"), sounds.settings.map { it.key })
            // The chime under its own label after them, as on the TV, outside what the note speaks for.
            val popUps = groups.last()
            assertEquals("Pop-ups from your home" to listOf("sounds_pop_ups"), popUps.title to popUps.settings.map { it.key })
            assertEquals("Chime" to null, popUps.settings.single().title to popUps.note)
            assertEquals(listOf("Quiet", "Medium", "Full"), sounds.settings[1].choices.map { it.second })
            assertEquals("Full", sounds.settings[1].value)
            assertEquals(listOf("auto" to "Same as the TV", "true" to "On", "false" to "Off"), sounds.settings[0].choices)
            assertEquals("true", sounds.settings[0].value)
            assertTrue(sounds.settings.drop(2).all { it.switch && it.value == "true" })
            assertEquals(null, sounds.note)

            // While Sounds is off the group says the rest waits for it.
            settings().set(Prefs.KEY_SOUNDS, "false")
            assertEquals("Sounds is off, so moving, opening and going back make no sound.", settings().groups().let { it[it.size - 2] }.note)

            // Under the same as the TV, the group says so only while the TV's own sounds are off.
            settings().set(Prefs.KEY_SOUNDS, "auto")
            assertEquals(null, settings(tvSounds = true).groups().let { it[it.size - 2] }.note)
            assertEquals("System sounds are off in the TV's settings, so moving, opening and going back make no sound. Turn them on there, or set Sounds to On.", settings(tvSounds = false).groups().let { it[it.size - 2] }.note)
            assertEquals(null, prefs.all.first().sounds)

            settings().set(Prefs.KEY_SOUNDS_VOLUME, "Quiet")
            settings().set(Prefs.Sound.Opening.key, "false")
            assertEquals(Prefs.SoundVolume.Quiet to setOf(Prefs.Sound.Opening), prefs.all.first().let { it.soundsVolume to it.soundsOff })
            assertThrows(PlatformException.Failed::class.java) { runBlocking { settings().set(Prefs.KEY_SOUNDS_VOLUME, "Loud") } }
            Unit
        } finally {
            prefs.restore(before)
        }
    }

    @Test
    fun theTvControlsSwitchIsOfferedOnlyOnATvThatHasThem() = runBlocking {
        fun keys(phone: PhoneSettings) = runBlocking { phone.groups().flatMap { it.settings }.map { it.key } }
        assertTrue(Prefs.KEY_SHOW_TV_CONTROLS in keys(settings(hasTvControls = true)))
        val without = settings(hasTvControls = false)
        assertFalse(Prefs.KEY_SHOW_TV_CONTROLS in keys(without))
        assertThrows(PlatformException.Failed::class.java) { runBlocking { without.set(Prefs.KEY_SHOW_TV_CONTROLS, "false") } }
        Unit
    }

    @Test
    fun everyChoiceThePhoneIsOfferedIsOneTheTvTakes() = runBlocking {
        val phone = settings()
        val before = prefs.exported()
        try {
            for (setting in phone.groups().flatMap { it.settings }.filter { it.key != "apps_only" }) {
                for ((value, _) in setting.choices) {
                    phone.set(setting.key, value)
                    assertEquals("${setting.key} set to $value", value, phone.groups().flatMap { it.settings }.first { it.key == setting.key }.value)
                }
                // A switch is on or off and nothing else, and every setting says what it is set to now.
                if (setting.switch) assertEquals(listOf("true", "false"), setting.choices.map { it.first })
            }
        } finally {
            prefs.restore(before)
        }
    }

    @Test
    fun thePersonsOwnThemesAreAmongTheThemesAndTheOneInUseCanBeChanged() = runBlocking<Unit> {
        val phone = settings()
        fun setting(key: String) = runBlocking { phone.groups().flatMap { it.settings }.firstOrNull { it.key == key } }
        try {
            prefs.addOwnTheme(Prefs.OwnTheme("1", "Sea", "Cyan.Rich.Dark.Amber.Bright"))
            assertEquals("own:1" to "Sea", setting("theme")!!.choices.last())
            // The colours are offered only while one of the person's own themes is in use.
            assertEquals(null, setting("own_walls"))
            val refused = assertThrows(PlatformException.Failed::class.java) { runBlocking { phone.set("own_walls", "Blue") } }
            assertEquals("The TV doesn't have that setting.", refused.detail)

            phone.set("theme", "own:1")
            assertEquals("own:1", setting("theme")!!.value)
            assertEquals("Sea", phone.groups().first { group -> group.settings.any { it.key == "own_walls" } }.title)
            assertEquals("Cyan" to "Cyan", setting("own_walls")!!.let { it.value to it.choices.first { (value, _) -> value == it.value }.second })
            assertEquals(listOf("Orange", "Amber", "Yellow", "Lime", "Cyan", "Sky blue", "Blue", "Violet", "Magenta", "Pink", "White", "Any colour"), setting("own_lamp")!!.choices.map { it.second })
            // Any colour brings a picker, which starts at the colour the lamp was and takes any other.
            assertEquals(null, setting("own_lamp_pick"))
            phone.set("own_lamp", "Picked")
            assertEquals(true, setting("own_lamp_pick")!!.colour)
            assertEquals("Any colour", setting("own_lamp_pick")!!.title)
            assertEquals(38 to 95, prefs.all.first().ownTheme!!.ownRoom().let { it.lampHue to it.lampColour })
            phone.set("own_lamp_pick", "#00FF00")
            assertEquals(120 to 100, prefs.all.first().ownTheme!!.ownRoom().let { it.lampHue to it.lampColour })
            assertEquals("#29ff29", setting("own_lamp_pick")!!.value)
            for (bad in listOf("green", "#00ff0", "00ff00", "#00ff00ff")) assertThrows(PlatformException.Failed::class.java) { runBlocking { phone.set("own_lamp_pick", bad) } }
            // The walls have none until they too are any colour.
            assertThrows(PlatformException.Failed::class.java) { runBlocking { phone.set("own_walls_pick", "#102030") } }
            phone.set("own_walls", "Picked")
            phone.set("own_walls_pick", "#102030")
            assertEquals(210 to 50, prefs.all.first().ownTheme!!.ownRoom().let { it.wallHue to it.wallColour })
            // A grey keeps the hue there was, and a pale tint is a little colour.
            phone.set("own_walls_pick", "#808080")
            assertEquals(210 to 0, prefs.all.first().ownTheme!!.ownRoom().let { it.wallHue to it.wallColour })
            phone.set("own_lamp_pick", "#ffe4e1")
            assertTrue(prefs.all.first().ownTheme!!.ownRoom().lampColour in 20..40)
            // A named colour chosen over a picked one leaves the pick to come back to.
            phone.set("own_lamp", "Pink")
            phone.set("own_lamp", "Picked")
            assertEquals(6, prefs.all.first().ownTheme!!.ownRoom().lampHue)
            phone.set("own_lamp", "Pink")
            phone.set("own_walls", "Grey")
            phone.set("own_lamp", "Pink")
            phone.set("own_depth", "Black")
            phone.set("own_glow", "Soft")
            assertEquals("Grey.Rich.Black.Pink.Soft", prefs.all.first().ownTheme?.room?.split('.')?.take(5)?.joinToString("."))
            // Grey walls have no colour to be faint or rich.
            assertEquals(null, setting("own_strength"))
            assertThrows(PlatformException.Failed::class.java) { runBlocking { phone.set("own_lamp", "Red") } }
        } finally {
            prefs.deleteOwnTheme("1")
            prefs.setTheme(Prefs.Theme.Dusk)
        }
    }

    @Test
    fun whatIsNotOnTheListCannotBeSetFromThePhone() = runBlocking {
        val phone = settings()
        for ((key, value) in listOf("onboarding_done" to "false", "companion_enabled" to "false", "theme" to "Neon", "show_clock" to "maybe", "start_action" to "open:app:x")) {
            val refused = assertThrows(PlatformException.Failed::class.java) { runBlocking { phone.set(key, value) } }
            assertEquals("The TV doesn't have that setting.", refused.detail)
        }
    }

    @Test
    fun appsOnlyReadsAsAskedUntilTheCoreHasCaughtUp() = runBlocking {
        var kept = false
        var now = 0L
        val asked = mutableListOf<Boolean>()
        val phone = settings(appsOnly = { kept }, setAppsOnly = { asked += it }, clock = { now })
        fun shown() = runBlocking { phone.groups().flatMap { it.settings }.first { it.key == "apps_only" }.value }
        phone.set("apps_only", "true")
        assertEquals(listOf(true), asked)
        // The core has not applied it yet, and the phone is not told the old value.
        assertEquals("true", shown())
        kept = true
        assertEquals("true", shown())
        // Changed back on the TV later, the phone follows the core again.
        kept = false
        assertEquals("false", shown())
        // A change the core never takes stops standing in after a while.
        phone.set("apps_only", "true")
        now += 10_000
        assertEquals("false", shown())
    }

    @Test
    fun theHintTurnedOnFromThePhoneIsOwedInFull() = runBlocking {
        val phone = settings()
        prefs.useHoldHint(learned = true)
        phone.set("hold_hints", "false")
        phone.set("hold_hints", "true")
        assertEquals(true to Prefs.HOLD_HINTS, prefs.all.first().let { it.holdHints to it.holdHintsLeft })
    }
}
