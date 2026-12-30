package tv.lounge.feature.home.tv

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.PixelFormat
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.view.Gravity
import android.view.WindowManager
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlin.math.ceil
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withContext
import tv.lounge.core.CoreClient
import tv.lounge.core.DeviceTier
import tv.lounge.design.Dimens
import tv.lounge.design.InLanguage
import tv.lounge.design.LocalUiSounds
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.design.LoungeThemeVariant
import tv.lounge.design.R as DesignR
import tv.lounge.design.UiSounds
import tv.lounge.design.systemReducedMotion
import tv.lounge.feature.home.ComposeWindow
import tv.lounge.feature.home.R
import tv.lounge.feature.home.ownColors
import tv.lounge.feature.home.settings.soundChoice
import tv.lounge.feature.home.sheets.RightSheet
import tv.lounge.feature.home.sheets.SheetHeading
import tv.lounge.feature.home.visualsFor
import tv.lounge.platform.Prefs
import tv.lounge.power.CecDevice
import tv.lounge.power.PowerSetup
import tv.lounge.power.PowerStatus

/**
 * The TV controls beside whatever is playing, in a window of the key service's own, so the app
 * underneath goes on. Nothing of it exists while it is closed. Used on the main thread only.
 */
class ControlsPanel(
    /** The key service, whose windows Android lets over other apps. */
    private val context: Context,
    /** What the panel shows, given what takes the first focus and what closes the panel. */
    private val rows: @Composable (FocusRequester, () -> Unit) -> Unit,
    /** The person's theme, language and text size around it. */
    private val look: @Composable (@Composable () -> Unit) -> Unit,
) {
    private class Up(val window: ComposeWindow) {
        val visible = MutableTransitionState(false).apply { targetState = true }
    }

    private val main = Handler(Looper.getMainLooper())
    private var up: Up? = null
    /** A panel on its way out, still drawn and no longer given any key. */
    private var leaving: Up? = null
    private val idle = Runnable { close() }
    private val ended = Runnable { end() }
    private val away = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent?) = close()
    }

    /** Whether the panel is up and has the remote's keys. */
    val isOpen: Boolean get() = up != null

    /** Opens the panel, and says whether it came up. */
    fun open(): Boolean {
        if (up != null) return true
        end()
        val next = Up(ComposeWindow(context, onKey = { stir() }, onBack = ::close))
        try {
            next.window.open(place()) { Panel(next) }
        } catch (e: RuntimeException) {
            Log.w("Lounge", "the TV controls could not open over the app in front", e)
            return false
        }
        up = next
        runCatching { ContextCompat.registerReceiver(context, away, AWAY, ContextCompat.RECEIVER_NOT_EXPORTED) }
        stir()
        return true
    }

    /** A key was pressed, so the panel stays a while longer. */
    fun stir() {
        if (up == null) return
        main.removeCallbacks(idle)
        main.postDelayed(idle, IDLE_MS)
    }

    /** Closes the panel. The app underneath has the keys again at once, while the panel slides away. */
    fun close() {
        val closing = up ?: return
        up = null
        forgetUp()
        leaving = closing
        closing.window.letGo()
        closing.visible.targetState = false
        // With the screen off nothing is drawn, and the slide would never end.
        main.postDelayed(ended, GONE_BY_MS)
    }

    /** Takes the panel away without a slide, as when the key service stops. */
    fun closeNow() {
        close()
        end()
    }

    private fun forgetUp() {
        main.removeCallbacks(idle)
        runCatching { context.unregisterReceiver(away) }
    }

    private fun end() {
        main.removeCallbacks(ended)
        leaving?.window?.close()
        leaving = null
    }

    @Composable
    private fun Panel(shown: Up) {
        look {
            RightSheet(shown.visible, "controls", 0, onDismiss = ::close, scrim = false) { first, _ -> rows(first, ::close) }
        }
        LaunchedEffect(shown) {
            snapshotFlow { shown.visible.isIdle && !shown.visible.currentState }.first { it }
            // The window goes once this frame is done with it.
            main.post { if (leaving === shown) end() }
        }
    }

    private fun place(): WindowManager.LayoutParams {
        val screen = context.resources.displayMetrics.widthPixels
        // A third of the screen, as wide as the sheets are in the home's own scale.
        val width = ceil(screen * Dimens.sheetWidth.value / 1920f).toInt()
        return WindowManager.LayoutParams(
            width,
            WindowManager.LayoutParams.MATCH_PARENT,
            WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL or WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN or
                WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS or WindowManager.LayoutParams.FLAG_HARDWARE_ACCELERATED,
            PixelFormat.TRANSLUCENT,
        ).apply {
            gravity = Gravity.TOP or Gravity.RIGHT
            title = "Lounge TV controls"
            if (Build.VERSION.SDK_INT >= 30) fitInsetsTypes = 0
        }
    }

    private companion object {
        /** How long the panel stays with no key pressed. */
        const val IDLE_MS = 30_000L
        /** Longer than the slide out takes. */
        const val GONE_BY_MS = 1_000L
        /** Home or another system window, the screen going off, and the screensaver. */
        val AWAY = IntentFilter().apply {
            @Suppress("DEPRECATION")
            addAction(Intent.ACTION_CLOSE_SYSTEM_DIALOGS)
            addAction(Intent.ACTION_SCREEN_OFF)
            addAction(Intent.ACTION_DREAMING_STARTED)
        }
    }
}

/** The person's theme, language and text size over [content], as the home sets them up, with no ground of its own behind it. */
@Composable
fun LookOver(prefs: Prefs, start: Prefs.UiPrefs, tier: DeviceTier, content: @Composable () -> Unit) {
    val uiPrefs by prefs.all.collectAsState(initial = start)
    val context = LocalContext.current
    var sounds by remember { mutableStateOf<UiSounds?>(null) }
    LaunchedEffect(Unit) {
        // The sounds are read once the panel has been drawn.
        repeat(2) { withFrameNanos { } }
        sounds = UiSounds(context)
    }
    SideEffect { sounds?.choice = uiPrefs.soundChoice() }
    DisposableEffect(Unit) { onDispose { sounds?.release() } }
    InLanguage(uiPrefs.language) {
        LoungeTheme(
            variant = LoungeThemeVariant.valueOf(uiPrefs.theme.name),
            own = uiPrefs.ownColors(),
            reducedMotion = uiPrefs.reducedMotion ?: systemReducedMotion(),
            visuals = visualsFor(tier, uiPrefs.liteMode, uiPrefs.liteKeeps),
            textScale = uiPrefs.textSize.scale,
            filled = false,
        ) {
            CompositionLocalProvider(LocalUiSounds provides sounds, content = content)
        }
    }
}

/**
 * What the panel holds, in the order someone in the middle of a film wants it: the volume, the
 * sleep timer, what switches at home, the inputs and turning off. Each row shows only where it
 * works, and none of them leaves the film but an input, which closes the panel.
 */
@Composable
fun ControlsPanelRows(core: CoreClient, power: PowerSetup, onKey: (String) -> Unit, firstFocus: FocusRequester, leave: () -> Unit) {
    val snapshot by core.snapshots.collectAsStateWithLifecycle()
    val status by power.status.collectAsStateWithLifecycle()
    val ready = status is PowerStatus.Ready
    var devices by remember { mutableStateOf<List<CecDevice>>(emptyList()) }
    val controls = rememberControlRuns(power) { sent -> if (sent.id != power.everythingOff.id) leave() }
    val presses = rememberSwitchRuns(core.snapshots, core::perform)
    val volume = rememberVolume()

    LaunchedEffect(Unit) { power.refresh() }
    LaunchedEffect(Unit) { withContext(Dispatchers.IO) { runCatching { core.refreshSwitches() } } }
    LaunchedEffect(ready) { if (ready && power.hasTvControls) devices = power.cecDevices() }
    LaunchedEffect(snapshot.kids) { if (snapshot.kids) leave() }

    SheetHeading(stringResource(DesignR.string.common_tv_controls), if (ready) null else stringResource(R.string.power_controls_not_connected))
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        VolumeRows(volume, onKey, firstFocus)
        SleepTimerRow(power, ready)
        val switches = switchesAtHome(snapshot)
        if (switches.isNotEmpty()) {
            ControlsLabel(stringResource(R.string.power_controls_at_home))
            switches.forEach { tile -> key(tile.id) { TileRow(tile, presses) } }
        }
        if (power.hasTvControls) {
            if (ready) SwitchTvRows(controls, power, devices)
        } else {
            val inputs = inputsOf(snapshot)
            if (inputs.isNotEmpty()) {
                ControlsLabel(stringResource(R.string.power_switch_tv_to))
                inputs.forEach { tile -> key(tile.id) { TileRow(tile, presses, LoungeIcons.Hdmi, done = leave) } }
            }
        }
        if (ready) when {
            power.hasTvControls -> EverythingOffRow(controls, power, stringResource(R.string.power_everything_off), stringResource(R.string.power_everything_off_value))
            power.isTelevision -> EverythingOffRow(controls, power, stringResource(R.string.power_phone_turn_tv_off), null)
            else -> EverythingOffRow(controls, power, stringResource(R.string.power_phone_sleep), null)
        }
    }
}
