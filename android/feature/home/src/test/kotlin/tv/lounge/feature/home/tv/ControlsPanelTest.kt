package tv.lounge.feature.home.tv

import android.content.Context
import android.content.ContextWrapper
import android.content.Intent
import android.media.AudioManager
import android.view.KeyEvent
import android.view.View
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.runtime.Composable
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.pressKey
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowLooper
import tv.lounge.core.CoreClient
import tv.lounge.core.HomeSnapshot
import tv.lounge.core.Performed
import tv.lounge.core.PlatformException
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.feature.home.ShownCore
import tv.lounge.feature.home.WITHIN_MS
import tv.lounge.feature.home.sheets.RightSheet
import tv.lounge.feature.home.sheets.SheetRow
import tv.lounge.feature.home.testRow
import tv.lounge.feature.home.testSnapshot
import tv.lounge.feature.home.testTile
import tv.lounge.feature.home.words
import tv.lounge.power.PowerSetup

/** The TV controls over another app: what they hold, where focus goes and how their window comes and goes. */
@OptIn(ExperimentalTestApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w960dp-h540dp-land-xhdpi")
class ControlsPanelTest {
    @get:Rule val rule = createAndroidComposeRule<ComponentActivity>()

    private fun thing(id: String, glyph: String?, on: Boolean? = false, action: String = "open:$id") =
        testTile(id, subtitle = if (on == true) "On" else "Off", glyph = glyph, on = on, action = action)

    private fun homeWith(vararg tiles: tv.lounge.core.Tile): HomeSnapshot = testSnapshot(rows = listOf(testRow("home", *tiles)))

    @Test
    fun only_what_one_press_switches_is_listed() {
        val shown = switchesAtHome(
            testSnapshot(
                rows = listOf(
                    testRow("apps", testTile("app:a")),
                    testRow(
                        "room", thing("lamp", "light"), thing("lock", "lock"), thing("alarm", "shield"), thing("garage", "garage"), thing("door", "door"), thing("window", "window"),
                        thing("heating", "thermostat"), thing("all lamps", "light", action = "control:sheet:h:lights"), thing("sensor", "light", on = null), thing("unnamed", null), thing("nothing to do", "plug", action = ""),
                    ),
                    testRow("scenes", thing("film", "scene", on = null), thing("lamp", "light"), thing("fan", "fan", on = true)),
                ),
            ),
        )
        assertEquals(listOf("lamp", "film", "fan"), shown.map { it.id })
        val many = homeWith(*Array(12) { thing("plug $it", "plug") })
        assertEquals((0 until MOST_SWITCHES).map { "plug $it" }, switchesAtHome(many).map { it.id })
        // One thing with a tile in two rows is told by the sheet both tiles offer.
        val twice = homeWith(thing("favourite", "plug").copy(more = "p:dev:plug"), thing("in its room", "plug").copy(more = "p:dev:plug"), thing("another", "plug").copy(more = "p:dev:other"))
        assertEquals(listOf("favourite", "another"), switchesAtHome(twice).map { it.id })
    }

    @Test
    fun a_press_waits_until_the_home_says_otherwise() {
        val lamp = thing("lamp", "light", on = false)
        assertFalse(saysOtherwise(homeWith(lamp), lamp))
        assertTrue(saysOtherwise(homeWith(thing("lamp", "light", on = true)), lamp))
        assertTrue(saysOtherwise(homeWith(lamp.copy(subtitle = "Off, 60%")), lamp))
        assertTrue(saysOtherwise(homeWith(), lamp))
    }

    @Test
    fun the_volume_is_one_row_only_where_it_is_set_here() {
        val half = VolumeLevel(8, 0, 15)
        val top = VolumeLevel(15, 0, 15)
        assertTrue(volumeIsSetHere(false, top, OutputKind.Speakers))
        assertTrue(volumeIsSetHere(false, VolumeLevel(0, 0, 15), OutputKind.Bluetooth))
        assertTrue(volumeIsSetHere(false, half, OutputKind.Hdmi))
        // At the top over a cable, the TV or the soundbar may be the one that sets it.
        assertFalse(volumeIsSetHere(false, top, OutputKind.HdmiArc))
        assertFalse(volumeIsSetHere(false, top, null))
        assertFalse(volumeIsSetHere(true, half, OutputKind.Speakers))
        assertFalse(volumeIsSetHere(false, VolumeLevel(0, 0, 0), OutputKind.Speakers))
        assertEquals(53, half.percent)
    }

    @Test
    fun a_step_that_changes_nothing_brings_the_buttons_back() {
        var level = VolumeLevel(14, 0, 15)
        var answers = true
        val volume = Volume({ level }, { by -> if (answers && by == AudioManager.ADJUST_RAISE) level = level.copy(at = (level.at + 1).coerceAtMost(15)) }, setHere = true)
        volume.step(up = true)
        assertEquals(15, volume.level.at)
        // At the top there is nowhere further to go, which is no fault.
        volume.step(up = true)
        assertTrue(volume.steps)
        answers = false
        volume.step(up = false)
        assertFalse(volume.steps)
    }

    private fun show(content: @Composable (FocusRequester) -> Unit) {
        rule.setContent { LoungeTheme { RightSheet(MutableTransitionState(true), "controls", 0, {}, scrim = false) { first, _ -> content(first) } } }
        rule.waitForIdle()
    }

    private fun focused(): String {
        rule.mainClock.advanceTimeBy(500)
        rule.waitForIdle()
        return rule.onAllNodes(isFocused(), useUnmergedTree = true).fetchSemanticsNodes().joinToString { it.words() }
    }

    private fun press(key: Key) = rule.onNode(isFocused()).performKeyInput { pressKey(key) }

    @Test
    fun focus_goes_from_the_volume_down_through_what_is_at_home() {
        val core = object : ShownCore(homeWith(thing("Lamp", "light"), thing("Lock", "lock"), thing("Film night", "scene", on = null))) {
            override fun refreshSwitches() = Unit
        }
        val keys = mutableListOf<String>()
        show { ControlsPanelRows(CoreClient(core), PowerSetup(rule.activity), { keys += it }, it, {}) }
        val first = focused()
        assertTrue(first, first.startsWith("Volume"))
        repeat(4) { press(Key.DirectionDown) }
        var at = focused()
        var steps = 0
        while (!at.startsWith("Film night") && steps++ < 4) { press(Key.DirectionDown); at = focused() }
        assertTrue(at, at.startsWith("Film night"))
        press(Key.DirectionUp)
        assertTrue(focused(), focused().startsWith("Lamp"))
        press(Key.DirectionCenter)
        rule.waitUntil(WITHIN_MS) { core.performed == listOf("open:Lamp") }
        // Nothing that lets someone in is offered, and Power Setup is spoken of rather than its rows left dead.
        assertEquals(0, rule.onAllNodes(hasText("Lock", substring = true)).fetchSemanticsNodes().size)
        assertEquals(1, rule.onAllNodes(hasText("Power Setup isn't connected", substring = true)).fetchSemanticsNodes().size)
        assertEquals(0, rule.onAllNodes(hasText("Sleep timer", substring = true)).fetchSemanticsNodes().size)
    }

    @Test
    fun kids_mode_starting_closes_the_panel() {
        val core = object : ShownCore(homeWith(thing("Lamp", "light"))) {
            override fun refreshSwitches() = Unit
        }
        val client = CoreClient(core)
        var left = 0
        show { ControlsPanelRows(client, PowerSetup(rule.activity), {}, it, { left++ }) }
        focused()
        assertEquals(0, left)
        rule.runOnUiThread { core.listener!!.onSnapshot(homeWith(thing("Lamp", "light")).copy(revision = 2uL, kids = true)) }
        rule.waitUntil(WITHIN_MS) { rule.waitForIdle(); left == 1 }
    }

    @Test
    fun focus_stays_on_the_volume_when_its_row_gives_way_to_the_buttons() {
        val volume = Volume({ VolumeLevel(8, 0, 15) }, {}, setHere = true)
        show { first -> VolumeRows(volume, {}, first) }
        assertTrue(focused(), focused().startsWith("Volume"))
        press(Key.DirectionRight)
        assertFalse(volume.steps)
        assertTrue(focused(), focused().startsWith("Volume up"))
    }

    @Test
    fun a_row_says_how_its_press_went() {
        var answer: Result<Performed> = Result.failure(PlatformException.Failed("busy"))
        val core = CoreClient(ShownCore(homeWith(thing("Lamp", "light"))))
        show { first ->
            val runs = rememberSwitchRuns(core.snapshots) { answer }
            SheetRow(LoungeIcons.Volume, "Volume", {}, focusRequester = first)
            TileRow(core.snapshots.value.rows.first().tiles.first(), runs)
        }
        focused()
        press(Key.DirectionDown)
        assertTrue(focused(), focused().contains("Off"))
        press(Key.DirectionCenter)
        rule.waitUntil(WITHIN_MS) { focused().contains("Didn't work") }
        answer = Result.success(Performed("Movie time set"))
        press(Key.DirectionCenter)
        rule.waitUntil(WITHIN_MS) { focused().contains("Movie time set") }
        rule.mainClock.advanceTimeBy(SENT_MS + 500)
        assertFalse(focused(), focused().contains("Movie time set"))
    }

    @Test
    fun a_timer_that_left_the_tv_on_says_so_until_it_is_used_again() {
        rule.activity.getSharedPreferences("sleep_timer", Context.MODE_PRIVATE).edit().putBoolean("failed", true).commit()
        val power = PowerSetup(rule.activity)
        power.sleepTimer.restore()
        show { SleepTimerRow(power, ready = false) }
        rule.onNode(hasText("Check that USB debugging is still on", substring = true)).assertExists()
        rule.onNode(hasText("Didn't work", substring = true)).assertExists()
        rule.runOnIdle { power.sleepTimer.cancel() }
        rule.waitForIdle()
        rule.onNode(hasText("Sleep timer", substring = true)).assertDoesNotExist()
    }

    private val windows get() = shadowOf(RuntimeEnvironment.getApplication().getSystemService(WindowManager::class.java)) as org.robolectric.shadows.ShadowWindowManagerImpl

    private fun shownWindows(): List<View> = windows.views.filter { (it.layoutParams as? WindowManager.LayoutParams)?.type == WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY }

    private fun panel(context: Context = RuntimeEnvironment.getApplication()) = ControlsPanel(
        context,
        rows = { first, _ -> SheetRow(LoungeIcons.Volume, "Volume", {}, focusRequester = first) },
        look = { content -> LoungeTheme(filled = false) { content() } },
    )

    private fun flags() = (shownWindows().single().layoutParams as WindowManager.LayoutParams).flags

    @Test
    fun the_panel_takes_the_keys_while_it_is_open_and_leaves_nothing_behind() {
        val panel = panel()
        rule.runOnUiThread { assertTrue(panel.open()) }
        rule.waitForIdle()
        assertTrue(panel.isOpen)
        val place = shownWindows().single().layoutParams as WindowManager.LayoutParams
        assertEquals(640, place.width)
        assertEquals(0, place.flags and WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE)
        assertTrue(focused(), focused().startsWith("Volume"))
        // The sheet keeps the home's own scale, though its window is a third as wide as the screen.
        assertEquals(543, rule.onNode(isFocused()).fetchSemanticsNode().size.width)
        // Back is heard as it comes up, and the keys are the film's again before the panel has slid away.
        rule.mainClock.autoAdvance = false
        press(Key.Back)
        assertFalse(panel.isOpen)
        assertTrue(flags() and WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE != 0)
        rule.mainClock.autoAdvance = true
        rule.waitForIdle()
        ShadowLooper.runUiThreadTasksIncludingDelayedTasks()
        assertEquals(emptyList<View>(), shownWindows())
        // It opens again after that.
        rule.runOnUiThread { assertTrue(panel.open()); panel.closeNow() }
        assertEquals(emptyList<View>(), shownWindows())
    }

    @Test
    fun the_panel_leaves_with_the_screen_with_home_and_by_itself() {
        val app = RuntimeEnvironment.getApplication()
        val panel = panel()
        @Suppress("DEPRECATION")
        for (gone in listOf(Intent.ACTION_SCREEN_OFF, Intent.ACTION_CLOSE_SYSTEM_DIALOGS, Intent.ACTION_DREAMING_STARTED)) {
            rule.runOnUiThread { panel.open() }
            assertTrue(panel.isOpen)
            app.sendBroadcast(Intent(gone))
            ShadowLooper.idleMainLooper()
            assertFalse(gone, panel.isOpen)
        }
        rule.runOnUiThread { panel.open() }
        ShadowLooper.idleMainLooper(29, java.util.concurrent.TimeUnit.SECONDS)
        rule.runOnUiThread { panel.stir() }
        ShadowLooper.idleMainLooper(29, java.util.concurrent.TimeUnit.SECONDS)
        assertTrue("a key gives it another half minute", panel.isOpen)
        ShadowLooper.idleMainLooper(2, java.util.concurrent.TimeUnit.SECONDS)
        assertFalse(panel.isOpen)
    }

    @Test
    fun a_window_android_refuses_leaves_nothing_open() {
        val app = RuntimeEnvironment.getApplication()
        val refusing = object : ContextWrapper(app) {
            override fun getSystemService(name: String): Any? {
                val real = super.getSystemService(name)
                if (name != Context.WINDOW_SERVICE) return real
                return java.lang.reflect.Proxy.newProxyInstance(javaClass.classLoader, arrayOf(WindowManager::class.java)) { _, method, args ->
                    if (method.name == "addView") throw WindowManager.BadTokenException("no")
                    method.invoke(real, *args.orEmpty())
                }
            }
        }
        val panel = panel(refusing)
        rule.runOnUiThread { assertFalse(panel.open()) }
        assertFalse(panel.isOpen)
        assertEquals(emptyList<View>(), shownWindows())
        assertNull(shadowOf(app).registeredReceivers.firstOrNull { it.intentFilter.hasAction(Intent.ACTION_DREAMING_STARTED) })
    }
}
