package tv.lounge.feature.home

import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowNetworkCapabilities
import tv.lounge.design.LoungeTheme
import tv.lounge.platform.AppNotification
import tv.lounge.feature.home.notifications.NotificationsShown
import tv.lounge.feature.home.tv.label

/** The top bar keeps focus at its ends (DESIGN.md §5.3) and hands Down to what is below it. */
@OptIn(ExperimentalTestApi::class)
@RunWith(RobolectricTestRunner::class)
class TopBarFocusTest {
    @get:Rule val rule = createComposeRule()

    private val focus = TopBarFocus()
    private val below = FocusRequester()
    private var searches = 0
    private val notices = MutableStateFlow(NotificationsShown())
    private var opened = 0
    private val offline = mutableStateOf(false)
    private var networkOpened = 0
    private var canListen = false
    private val soundThrough = mutableStateOf<String?>(null)
    private var soundOpened = 0
    private var listened = 0

    private fun notice(key: String) = AppNotification(key, "tv.shop", "Shop", "Title $key", "", postedAt = 0, dismissible = true, opens = true)

    /**
     * The top bar with focusable boxes where the playbill's button and the strip's last tile sit:
     * below it and off to either side, where a d-pad search from an end would otherwise land.
     */
    private fun showTopBar() {
        rule.setContent {
            LoungeTheme {
                Box(Modifier.fillMaxSize()) {
                    Box(Modifier.offset(x = 96.dp, y = 300.dp).size(200.dp, 56.dp).testTag("left below").focusRequester(below).focusable())
                    Box(Modifier.offset(x = 1700.dp, y = 300.dp).size(400.dp, 130.dp).testTag("right below").focusable())
                    TopBar(
                        showTvControls = true,
                        showGuide = true,
                        nowPlaying = null,
                        notifications = notices,
                        offline = { offline.value },
                        focus = focus,
                        downFocus = { below },
                        onFocused = {},
                        onSearch = { searches++ },
                        onTvControls = {},
                        onGuide = {},
                        onNowPlaying = {},
                        onNotifications = { opened++ },
                        onOffline = { networkOpened++ },
                        onVoice = if (canListen) ({ listened++ }) else null,
                        soundThrough = { soundThrough.value },
                        onSound = { soundOpened++ },
                        onSettings = {},
                    )
                }
            }
        }
    }

    private fun press(key: Key) {
        rule.onNode(isFocused()).performKeyInput { pressKey(key) }
        rule.waitForIdle()
    }

    private fun assertFocusedButton(label: String) = rule.onNode(isFocused()).assert(hasContentDescription(label))

    /** Puts the TV's traffic through a VPN over Wi-Fi, or takes the VPN away. */
    private fun vpn(up: Boolean) {
        val manager = RuntimeEnvironment.getApplication().getSystemService(ConnectivityManager::class.java)
        val reach = ShadowNetworkCapabilities.newInstance().also {
            shadowOf(it).addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
            shadowOf(it).addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
            if (up) shadowOf(it).addTransportType(NetworkCapabilities.TRANSPORT_VPN)
        }
        shadowOf(manager).setNetworkCapabilities(manager.activeNetwork, reach)
        shadowOf(manager).networkCallbacks.forEach { it.onCapabilitiesChanged(manager.activeNetwork!!, reach) }
        rule.waitForIdle()
    }

    @Test
    fun aVpnIsMarkedBeforeTheClockAndTakesNoFocus() {
        vpn(up = true)
        showTopBar()
        rule.onNode(hasContentDescription("Connected through a VPN")).assertExists()
        // Right from Settings stays on Settings: the mark is not a stop.
        rule.runOnIdle { focus.settings.requestFocus() }
        press(Key.DirectionRight)
        assertFocusedButton("Settings")
        // It leaves with the VPN and comes back with it.
        vpn(up = false)
        rule.onNode(hasContentDescription("Connected through a VPN")).assertDoesNotExist()
        vpn(up = true)
        rule.onNode(hasContentDescription("Connected through a VPN")).assertExists()
    }

    @Test
    fun leftFromTheFirstButtonStaysInTheTopBar() {
        showTopBar()
        rule.runOnIdle { focus.search.requestFocus() }
        press(Key.DirectionLeft)
        assertFocusedButton("Search")
    }

    @Test
    fun rightFromTheLastButtonStaysInTheTopBar() {
        showTopBar()
        rule.runOnIdle { focus.settings.requestFocus() }
        press(Key.DirectionRight)
        assertFocusedButton("Settings")
    }

    @Test
    fun leftAndRightMoveAlongTheBar() {
        showTopBar()
        rule.runOnIdle { focus.search.requestFocus() }
        press(Key.DirectionRight)
        assertFocusedButton("TV guide")
        press(Key.DirectionRight)
        press(Key.DirectionRight)
        assertFocusedButton("Settings")
        press(Key.DirectionLeft)
        assertFocusedButton("TV controls")
    }

    @Test
    fun theNotificationsChipSitsBeforeSettingsWhileThereIsSomethingToRead() {
        showTopBar()
        rule.runOnIdle { focus.settings.requestFocus() }
        press(Key.DirectionLeft)
        assertFocusedButton("TV controls")

        notices.value = NotificationsShown(listOf(notice("a"), notice("b")), fresh = 1)
        rule.waitForIdle()
        press(Key.DirectionRight)
        rule.onNode(isFocused()).assert(hasContentDescription("2 notifications, 1 new"))
        press(Key.DirectionCenter)
        rule.runOnIdle { assertEquals(1, opened) }
        // Settings is still the end of the bar.
        press(Key.DirectionRight)
        assertFocusedButton("Settings")
        press(Key.DirectionRight)
        assertFocusedButton("Settings")

        // Once they have been seen the chip says how many and no more, and it leaves with the last.
        notices.value = NotificationsShown(listOf(notice("a")), fresh = 0)
        rule.waitForIdle()
        rule.onNode(hasContentDescription("1 notification")).assertExists()
        notices.value = NotificationsShown()
        rule.waitForIdle()
        rule.onNode(hasContentDescription("1 notification")).assertDoesNotExist()
        press(Key.DirectionLeft)
        assertFocusedButton("TV controls")
    }

    @Test
    fun aChipThatLeavesWhileItIsTheBarsRememberedButtonHandsItsPlaceToSettings() {
        showTopBar()
        notices.value = NotificationsShown(listOf(notice("a")), fresh = 1)
        rule.waitForIdle()
        rule.runOnIdle { focus.notifications.requestFocus() }
        rule.onNode(isFocused()).assert(hasContentDescription("1 notification, 1 new"))
        // Focus goes elsewhere, as into the panel.
        press(Key.DirectionDown)
        rule.onNodeWithTag("left below").assertIsFocused()
        // The last notification is dismissed there, and focus is sent to Settings in the same
        // moment, before the bar has let go of the chip.
        rule.runOnIdle {
            notices.value = NotificationsShown()
            focus.settings.requestFocus()
        }
        rule.waitForIdle()
        assertFocusedButton("Settings")
    }

    @Test
    fun theNoConnectionButtonSitsBeforeSettingsWhileTheTvHasNoNetwork() {
        showTopBar()
        rule.runOnIdle { focus.settings.requestFocus() }
        offline.value = true
        rule.waitForIdle()
        press(Key.DirectionLeft)
        assertFocusedButton("No connection")
        press(Key.DirectionCenter)
        rule.runOnIdle { assertEquals(1, networkOpened) }
        press(Key.DirectionRight)
        assertFocusedButton("Settings")

        // It leaves when the network is back.
        offline.value = false
        rule.waitForIdle()
        rule.onNode(hasContentDescription("No connection")).assertDoesNotExist()
        press(Key.DirectionLeft)
        assertFocusedButton("TV controls")
    }

    @Test
    fun theNoConnectionButtonThatLeavesWhileRememberedHandsItsPlaceToSettings() {
        showTopBar()
        offline.value = true
        rule.waitForIdle()
        rule.runOnIdle { focus.offline.requestFocus() }
        assertFocusedButton("No connection")
        press(Key.DirectionDown)
        rule.onNodeWithTag("left below").assertIsFocused()
        // The network comes back, and focus is sent to Settings before the bar has let go of the button.
        rule.runOnIdle {
            offline.value = false
            focus.settings.requestFocus()
        }
        rule.waitForIdle()
        assertFocusedButton("Settings")
    }

    @Test
    fun speakSitsAfterSearchOnATvThatCanListen() {
        canListen = true
        showTopBar()
        rule.runOnIdle { focus.search.requestFocus() }
        press(Key.DirectionRight)
        rule.onNode(isFocused()).assert(hasContentDescription("Search by voice"))
        press(Key.DirectionCenter)
        rule.runOnIdle { assertEquals(1, listened) }
        // Search is still the first button in the bar.
        press(Key.DirectionLeft)
        press(Key.DirectionLeft)
        assertFocusedButton("Search")
    }

    @Test
    fun aBluetoothDeviceTheSoundGoesToIsNamedBeforeSettings() {
        showTopBar()
        rule.runOnIdle { focus.settings.requestFocus() }
        soundThrough.value = "WH-1000XM4"
        rule.waitForIdle()
        press(Key.DirectionLeft)
        rule.onNode(isFocused()).assert(hasContentDescription("Sound through WH-1000XM4"))
        press(Key.DirectionCenter)
        rule.runOnIdle { assertEquals(1, soundOpened) }
        // It leaves when the sound is back in the room.
        press(Key.DirectionRight)
        soundThrough.value = null
        rule.waitForIdle()
        rule.onNode(hasContentDescription("Sound through WH-1000XM4")).assertDoesNotExist()
        press(Key.DirectionLeft)
        assertFocusedButton("TV controls")
    }

    @Test
    fun downLeavesForWhatIsBelow() {
        showTopBar()
        rule.runOnIdle { focus.settings.requestFocus() }
        press(Key.DirectionDown)
        rule.onNodeWithTag("left below").assertIsFocused()
    }

    @Test
    fun accessibilityServicesCanPressAButton() {
        showTopBar()
        rule.onNode(hasContentDescription("Search") and SemanticsMatcher.keyIsDefined(SemanticsActions.OnClick)).performSemanticsAction(SemanticsActions.OnClick)
        rule.runOnIdle { assertEquals(1, searches) }
    }

    // Drawn with real text, so the widths are the TV's.
    @Test
    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    @Config(qualifiers = "w1920dp-h1080dp-land-mdpi")
    fun onAFullBarTheNotificationsLabelKeepsToItsNumberAndSettingsKeepsItsWord() {
        canListen = true
        notices.value = NotificationsShown(listOf(notice("a"), notice("b"), notice("c")))
        showTopBar()
        fun width(name: String) = rule.onNode(hasContentDescription(name)).fetchSemanticsNode().size.width
        val settings = width("Settings")
        assertTrue(width("3 notifications") > settings)

        soundThrough.value = "WH-1000XM4"
        offline.value = true
        rule.waitForIdle()
        assertTrue(width("3 notifications") < settings)
        assertEquals(settings, width("Settings"))
    }
}
