package tv.lounge.platform

import android.view.KeyEvent
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import tv.lounge.core.PlatformException

/**
 * An arrow from the phone goes to Lounge's window in front, to the app in front through Power
 * Setup, or is refused. What only the home screen can open is refused while none is drawn.
 */
@RunWith(RobolectricTestRunner::class)
class PhoneKeysTest {
    private val context = RuntimeEnvironment.getApplication()
    private val platform = AndroidPlatform(context)
    private val pressed = mutableListOf<Int>()

    init {
        platform.pressForOtherApps = { pressed += it }
    }

    @Test
    fun withNoHomeScreenDrawnAKeyGoesToTheAppInFront() {
        platform.keysForOtherApps = { true }
        platform.sendKey("down")
        assertEquals(listOf(KeyEvent.KEYCODE_DPAD_DOWN), pressed)
    }

    @Test
    fun withNoHomeScreenAndNoPowerSetupAKeyIsRefusedWithTheReason() {
        val refused = assertThrows(PlatformException.Failed::class.java) { platform.sendKey("down") }
        assertEquals(context.getString(R.string.android_platform_keys_need_power_setup), refused.detail)
        assertTrue(pressed.isEmpty())
    }

    @Test
    fun withNoHomeScreenDrawnWhatOpensOnItIsRefusedWithTheReason() {
        for (command in listOf("ask:what is on", "search:dune", "tv:open", "update")) {
            val refused = assertThrows(PlatformException.Failed::class.java) { platform.control(command) }
            assertEquals(context.getString(R.string.android_platform_not_in_front), refused.detail)
        }
    }

    @Test
    fun aHomeScreenTakesWhatOpensOnIt() = runBlocking {
        val command = async(Dispatchers.Unconfined, start = CoroutineStart.UNDISPATCHED) { platform.commands.first() }
        platform.control("search:dune")
        assertEquals(UiCommand.Search("dune"), command.await())
    }

    @Test
    fun inFrontAKeyGoesToLoungesOwnWindow() = runBlocking {
        platform.inFront = { true }
        platform.keysForOtherApps = { true }
        val command = async(Dispatchers.Unconfined, start = CoroutineStart.UNDISPATCHED) { platform.commands.first() }
        platform.sendKey("back")
        assertEquals(UiCommand.Key(KeyEvent.KEYCODE_BACK), command.await())
        assertTrue(pressed.isEmpty())
    }
}
