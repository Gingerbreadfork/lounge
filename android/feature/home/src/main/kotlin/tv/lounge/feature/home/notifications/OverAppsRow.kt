package tv.lounge.feature.home.notifications

import android.provider.Settings
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.feature.home.R
import tv.lounge.feature.home.sheets.SheetRow
import tv.lounge.feature.home.sheets.WHOLE
import tv.lounge.feature.home.tv.RunState
import tv.lounge.platform.RemoteButtonKeys
import tv.lounge.power.PowerSetup
import tv.lounge.power.PowerStatus

/**
 * Offers to let Lounge's warnings show over other apps, while they cannot and Power Setup can
 * allow it. [about] says which warning the sheet it stands in would otherwise not show.
 */
@Composable
internal fun OverAppsRow(power: PowerSetup, about: String) {
    val context = LocalContext.current
    val resources = LocalResources.current
    val ready = power.status.collectAsStateWithLifecycle().value is PowerStatus.Ready
    // The key service draws over other apps by itself.
    val byKeys by RemoteButtonKeys.on.collectAsStateWithLifecycle()
    val action = remember(power) { power.drawOverApps }
    val running = action.id in power.running.collectAsStateWithLifecycle().value
    val last = power.results.collectAsStateWithLifecycle().value[action.id]
    // Once pressed the row stays while its sheet is open, so nothing moves from under the remote.
    var pressed by remember { mutableStateOf(false) }
    val allowed = remember(running) { Settings.canDrawOverlays(context) }
    if (!pressed && (!ready || byKeys || allowed)) return
    val run = when {
        !pressed -> null
        running -> RunState.Running
        allowed -> RunState.Done("")
        last != null && !last.ok -> RunState.Failed(last.said ?: PowerSetup.failureSentence(resources, last.output))
        else -> RunState.DidntTake(R.string.power_action_didnt_take)
    }
    OverAppsRow(action.title, about, run) {
        pressed = true
        // In Power Setup's own scope, so leaving the sheet does not stop it half way.
        power.start(action)
    }
}

/** The row as it stands: [run] is how its press went, or null before one. */
@Composable
internal fun OverAppsRow(title: String, about: String, run: RunState?, onPress: () -> Unit) {
    val colors = LoungeTheme.colors
    SheetRow(
        icon = LoungeIcons.Bell,
        title = title,
        subtitle = (run as? RunState.Failed)?.reason ?: about,
        subtitleLines = WHOLE,
        value = when (run) {
            RunState.Running -> stringResource(R.string.power_action_running)
            is RunState.Done -> stringResource(R.string.power_action_done)
            is RunState.Failed -> stringResource(R.string.power_action_failed)
            is RunState.DidntTake -> stringResource(R.string.power_action_didnt_take)
            null -> null
        },
        accent = when (run) {
            is RunState.Done -> colors.signal
            is RunState.Failed, is RunState.DidntTake -> colors.ember
            else -> colors.houselight
        },
        onClick = { if (run != RunState.Running && run !is RunState.Done) onPress() },
    )
}
