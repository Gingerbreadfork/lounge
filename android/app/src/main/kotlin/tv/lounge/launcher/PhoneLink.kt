package tv.lounge.launcher

import android.content.Context
import android.view.KeyEvent
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import tv.lounge.collector.media.NotificationFeed
import tv.lounge.core.CoreClient
import tv.lounge.core.PlatformException
import tv.lounge.feature.home.notifications.LastMinuteCard
import tv.lounge.feature.home.phone.PhoneNotifications
import tv.lounge.feature.home.phone.PhoneSettings
import tv.lounge.feature.home.tv.PhoneTvControls
import tv.lounge.platform.AndroidPlatform
import tv.lounge.platform.Prefs
import tv.lounge.power.PowerSetup
import tv.lounge.power.PowerStatus

/**
 * What a paired phone needs of the TV whether or not the home screen is drawn: the page itself,
 * the TV's controls, settings and notifications, and keys for the app in front.
 */
internal class PhoneLink(
    private val context: Context,
    private val platform: AndroidPlatform,
    private val prefs: Prefs,
    private val power: PowerSetup,
    private val lastMinute: () -> LastMinuteCard,
) {
    /** Keys for the app in front, sent one at a time so they arrive in the order pressed. */
    private val keys = Channel<tv.lounge.power.PowerAction>(capacity = 16, onBufferOverflow = BufferOverflow.DROP_OLDEST)

    /** Follows the settings and passes keys on, from the start of the process. */
    fun start(scope: CoroutineScope) {
        platform.keysForOtherApps = { power.status.value is PowerStatus.Ready }
        platform.pressForOtherApps = { keyCode -> scope.launch(Dispatchers.Main) { press(keyCode) } }
        // Notifications are read only while the setting is on, and let go of when it is turned off.
        // The feed belongs to the main thread, where Android calls its listener.
        scope.launch(Dispatchers.Main) {
            prefs.notifications.map { it.shown }.distinctUntilChanged().collect { NotificationFeed.reading = it }
        }
        scope.launch(Dispatchers.IO) {
            for (action in keys) {
                runCatching { power.run(action) }.onFailure {
                    android.util.Log.w("Lounge", "key through Power Setup: ${it.message}")
                    // A connection that has gone is found out now, so the next key is refused with the reason.
                    runCatching { power.refresh() }
                }
            }
        }
    }

    /** Serves the phone's page and answers it, once the core has opened. */
    suspend fun serve(core: CoreClient) {
        // The phone's TV controls are the TV controls sheet's own rows.
        val phoneTv = PhoneTvControls(power, context)
        platform.listTvControls = { runBlocking { phoneTv.list() } }
        platform.pressTvControl = { id -> runBlocking { phoneTv.run(id) } }
        // Its settings and notifications too, in the TV's own words.
        val phoneSettings = PhoneSettings(context, prefs, core) { power.hasTvControls }
        val phoneNotices = PhoneNotifications(context, prefs, NotificationFeed)
        platform.phoneViews = { what ->
            runBlocking {
                when (what) {
                    "settings" -> phoneSettings.json()
                    "notifications" -> phoneNotices.json()
                    else -> throw PlatformException.Failed("Unknown view: $what")
                }
            }
        }
        platform.phoneCommand = { command ->
            runBlocking {
                when {
                    command.startsWith("setting:") -> command.removePrefix("setting:").let { phoneSettings.set(it.substringBefore('='), it.substringAfter('=', "")) }
                    command == "notification:dismiss_all" -> phoneNotices.dismiss(null)
                    command.startsWith("notification:dismiss:") -> phoneNotices.dismiss(command.removePrefix("notification:dismiss:"))
                    else -> throw PlatformException.Failed("Unknown control: $command")
                }
            }
        }
        open(core)
    }

    /** Starts the phone's page where it is turned on and not yet up. A start that failed is tried again by the next home screen. */
    suspend fun open(core: CoreClient) {
        if (!prefs.companionEnabled.first()) return
        withContext(Dispatchers.IO) { if (core.companionStatus().running) null else core.startCompanion(CoreClient.COMPANION_PORT) }
            ?.onSuccess { android.util.Log.i("Lounge", "companion: ${it.url}") }
            ?.onFailure { android.util.Log.w("Lounge", "companion: ${it.message}") }
    }

    /** A key for the app in front. The sleep timer's card takes it first, as it takes one from the remote. */
    private fun press(keyCode: Int) {
        val card = lastMinute()
        val taken = card.onKey(KeyEvent(KeyEvent.ACTION_DOWN, keyCode))
        card.onKey(KeyEvent(KeyEvent.ACTION_UP, keyCode))
        if (!taken) power.inputKey(keyCode)?.let { keys.trySend(it) }
    }
}
