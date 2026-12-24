package tv.lounge.feature.home.tv

import android.content.res.Resources
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.tv.material3.Text
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.design.R as DesignR
import tv.lounge.feature.home.R
import tv.lounge.feature.home.notifications.OverAppsRow
import tv.lounge.feature.home.sheets.SheetRow
import tv.lounge.feature.home.sheets.WHOLE
import tv.lounge.feature.home.title
import tv.lounge.power.CecDevice
import tv.lounge.power.PowerAction
import tv.lounge.power.PowerSetup
import tv.lounge.power.PowerStatus
import tv.lounge.power.PrivilegedException
import tv.lounge.power.sleepStep

/** A TV control that did not work, as a sentence with what to try. */
internal fun controlFailure(resources: Resources, action: PowerAction, power: PowerSetup): String = when (action) {
    power.everythingOff -> resources.getString(R.string.power_control_no_sleep)
    else -> resources.getString(R.string.power_control_no_answer)
}

/** Runs the TV controls that go through Power Setup, and keeps how each last went for its row to say. */
@Stable
internal class ControlRuns(private val power: PowerSetup, private val resources: Resources, private val scope: CoroutineScope, private val onSent: (PowerAction) -> Unit) {
    private val runs = mutableStateMapOf<String, RunState>()

    /** How [action] last went, or null once that is no news. */
    fun of(action: PowerAction): RunState? = runs[action.id]

    fun run(action: PowerAction) {
        if (runs[action.id] == RunState.Running) return
        runs[action.id] = RunState.Running
        scope.launch {
            val result = try {
                val r = power.run(action)
                if (r.ok) RunState.Done(r.output) else RunState.Failed(controlFailure(resources, action, power))
            } catch (e: PrivilegedException) {
                RunState.Failed(e.message ?: controlFailure(resources, action, power))
            }
            runs[action.id] = result
            // A failure stays with its row until it is pressed again, so there is time to read it.
            if (result is RunState.Done) {
                onSent(action)
                delay(SENT_MS)
                if (runs[action.id] == result) runs.remove(action.id)
            }
        }
    }
}

/** How long a row says that a press was sent. */
internal const val SENT_MS = 2_500L

/** [onSent] is told of each control that ran. */
@Composable
internal fun rememberControlRuns(power: PowerSetup, onSent: (PowerAction) -> Unit = {}): ControlRuns {
    val resources = LocalResources.current
    val scope = rememberCoroutineScope()
    val sent = rememberUpdatedState(onSent)
    return remember(power, resources) { ControlRuns(power, resources, scope) { sent.value(it) } }
}

/** What a control's row says at its end: how the last press went, or [idle] with nothing to tell. */
@Composable
internal fun runValue(run: RunState?, idle: String?): String? = when (run) {
    RunState.Running -> stringResource(R.string.power_control_sending)
    is RunState.Done -> stringResource(R.string.power_control_sent)
    is RunState.Failed, is RunState.DidntTake -> stringResource(R.string.power_control_didnt_work)
    null -> idle
}

/** The colour of [runValue]. */
@Composable
internal fun runAccent(run: RunState?, idle: Color = LoungeTheme.colors.dust): Color = when (run) {
    is RunState.Done -> LoungeTheme.colors.signal
    is RunState.Failed, is RunState.DidntTake -> LoungeTheme.colors.ember
    RunState.Running -> LoungeTheme.colors.houselight
    null -> idle
}

/** A row that runs [action], and says how that went. */
@Composable
internal fun ControlRow(
    runs: ControlRuns,
    action: PowerAction,
    icon: ImageVector,
    title: String,
    idle: String? = null,
    idleAccent: Color = LoungeTheme.colors.dust,
    focusRequester: FocusRequester? = null,
) {
    val run = runs.of(action)
    SheetRow(
        icon = icon,
        title = title,
        subtitle = (run as? RunState.Failed)?.reason,
        subtitleLines = WHOLE,
        value = runValue(run, idle),
        accent = runAccent(run, idleAccent),
        onClick = { runs.run(action) },
        focusRequester = focusRequester,
    )
}

/** Puts this device to sleep, and the TV with it. */
@Composable
internal fun EverythingOffRow(runs: ControlRuns, power: PowerSetup, title: String, idle: String?) =
    ControlRow(runs, power.everythingOff, LoungeIcons.Power, title, idle = idle, idleAccent = LoungeTheme.colors.ember)

/**
 * The sleep timer. Left and Right step the time, and OK steps it on to the next and then off. A
 * timer left running while Power Setup is away still shows, so it can be taken back, and so does
 * one that last ended with the TV still on, which says what to do about it.
 */
@Composable
internal fun SleepTimerRow(power: PowerSetup, ready: Boolean) {
    val colors = LoungeTheme.colors
    val scope = rememberCoroutineScope()
    val endsAt by power.sleepTimer.endsAt.collectAsStateWithLifecycle()
    val failed by power.sleepTimer.failed.collectAsStateWithLifecycle()
    var clock by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(endsAt) {
        while (endsAt != null) {
            clock = System.currentTimeMillis()
            delay(15_000)
        }
    }
    val left = sleepMinutesLeft(endsAt, clock)
    fun step(forward: Boolean, able: Boolean) {
        val minutes = if (able) sleepStep(left, forward) else 0
        if (minutes == 0) power.sleepTimer.cancel() else power.sleepTimer.set(minutes)
        clock = System.currentTimeMillis()
    }
    fun press(forward: Boolean) {
        // After a failure the person may just have put the connection right, so it is looked at again first.
        if (ready || !failed) step(forward, ready) else scope.launch { if (power.refresh() is PowerStatus.Ready) step(forward, able = true) }
    }
    if (ready || failed || endsAt != null) SheetRow(
        icon = LoungeIcons.Sleep,
        title = stringResource(R.string.power_sleep_timer),
        subtitle = stringResource(if (failed) R.string.power_sleep_timer_failed else R.string.power_sleep_timer_subtitle),
        subtitleLines = WHOLE,
        value = when {
            failed -> stringResource(R.string.power_control_didnt_work)
            left != null -> pluralStringResource(R.plurals.power_sleep_timer_left, left, left)
            else -> stringResource(DesignR.string.common_off)
        },
        accent = when {
            failed -> colors.ember
            left != null -> colors.houselight
            else -> colors.dust
        },
        onClick = { press(forward = true) },
        onCycle = { by -> press(forward = by > 0) },
    )
    if (endsAt != null) OverAppsRow(power, stringResource(R.string.power_sleep_timer_warning_unseen))
}

/** The label over a group of the TV controls' rows. */
@Composable
internal fun ControlsLabel(text: String) {
    Spacer(Modifier.height(12.dp))
    Text(text, style = LoungeTheme.typography.meta, color = LoungeTheme.colors.dust)
}

/** The other devices plugged into the TV, each switched to with a press, under their own label. */
@Composable
internal fun SwitchTvRows(runs: ControlRuns, power: PowerSetup, devices: List<CecDevice>) {
    val others = switchable(devices)
    if (others.isEmpty()) return
    ControlsLabel(stringResource(R.string.power_switch_tv_to))
    others.forEach { d ->
        ControlRow(runs, power.selectDevice(d), LoungeIcons.Hdmi, d.name, idle = stringResource(if (d.isOn) R.string.power_device_on else R.string.power_device_standby))
    }
}

/** Volume as the remote's own buttons do it, for sound that comes out of a TV or a soundbar with a volume of its own. */
@Composable
internal fun VolumeKeyRows(onKey: (String) -> Unit, focusRequester: FocusRequester? = null) {
    SheetRow(icon = LoungeIcons.Volume, title = stringResource(R.string.power_controls_volume_up), onClick = { onKey("volume_up") }, focusRequester = focusRequester)
    SheetRow(icon = LoungeIcons.Volume, title = stringResource(R.string.power_controls_volume_down), onClick = { onKey("volume_down") })
    SheetRow(icon = LoungeIcons.Mute, title = stringResource(R.string.power_controls_mute), onClick = { onKey("mute") })
}
