package tv.lounge.feature.home.settings

import android.app.Activity
import android.content.Intent
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.power.PowerSetup
import tv.lounge.power.PowerStatus
import tv.lounge.power.PrivilegedException
import tv.lounge.update.reopenIntent
import tv.lounge.feature.home.R
import tv.lounge.feature.home.sheets.SheetRow
import tv.lounge.feature.home.sheets.WHOLE

/** What the restart rows work with. Settings takes it this way to stay under its register limit. */
internal class Restarts(val power: PowerSetup?, val onPowerSetup: () -> Unit)

internal val LocalRestarts = compositionLocalOf { Restarts(null) {} }

/** How long the TV has to go down. Lounge goes with it, so being here after this means it did not restart. */
private const val RESTART_WAIT_MS = 30_000L

/** The row in Settings, This TV that restarts the TV, which only Power Setup can do. [focusRequester] is for the way back from Power Setup. */
@Composable
internal fun RestartTvRow(focusRequester: FocusRequester? = null) {
    val restarts = LocalRestarts.current
    val power = restarts.power ?: return
    val resources = LocalResources.current
    val scope = rememberCoroutineScope()
    val status by power.status.collectAsStateWithLifecycle()
    var sending by remember { mutableStateOf(false) }
    var failure by remember { mutableStateOf<String?>(null) }
    val connected = status is PowerStatus.Ready
    RestartTvRow(connected, sending, failure, focusRequester) {
        if (!connected) return@RestartTvRow restarts.onPowerSetup()
        sending = true
        failure = null
        scope.launch {
            failure = try {
                // Finished in Power Setup's scope, so closing the sheet does not stop it half way.
                val result = power.finish { power.run(power.restart) }
                if (result.ok) null else PowerSetup.failureSentence(resources, result.output)
            } catch (e: PrivilegedException) {
                e.message ?: resources.getString(R.string.power_control_didnt_work)
            }
            if (failure == null) {
                delay(RESTART_WAIT_MS)
                failure = resources.getString(R.string.restart_tv_did_not_restart)
            }
            sending = false
        }
    }
}

/**
 * The row as it stands. When [connected], OK asks once more and then calls [onGo] to restart;
 * without Power Setup, OK calls it at once to open that. A [failure] stays under the title.
 */
@Composable
internal fun RestartTvRow(connected: Boolean, sending: Boolean, failure: String?, focusRequester: FocusRequester? = null, onGo: () -> Unit) {
    val colors = LoungeTheme.colors
    var asking by remember { mutableStateOf(false) }
    SheetRow(
        icon = LoungeIcons.Power,
        title = stringResource(if (asking) R.string.restart_tv_confirm else R.string.restart_tv_title),
        titleColor = if (asking) colors.ember else colors.limelight,
        subtitle = failure ?: stringResource(if (connected) R.string.restart_tv_subtitle else R.string.restart_tv_needs_power_setup),
        subtitleLines = WHOLE,
        value = when {
            sending -> stringResource(R.string.restart_tv_restarting)
            failure != null -> stringResource(R.string.power_control_didnt_work)
            else -> null
        },
        accent = when {
            sending -> colors.houselight
            failure != null -> colors.ember
            else -> colors.dust
        },
        modifier = Modifier.onFocusChanged { if (!it.isFocused) asking = false },
        focusRequester = focusRequester,
        onClick = {
            when {
                sending -> Unit
                connected && !asking -> asking = true
                else -> {
                    asking = false
                    onGo()
                }
            }
        },
    )
}

/** The row in Settings, About and updates that starts Lounge again. */
@Composable
internal fun RestartLoungeRow() {
    val context = LocalContext.current
    SheetRow(
        icon = LoungeIcons.Refresh,
        title = stringResource(R.string.restart_lounge_title),
        subtitle = stringResource(R.string.restart_lounge_subtitle),
        subtitleLines = WHOLE,
        onClick = { (context as? Activity)?.let(::restartLounge) },
    )
}

/** Opens Lounge again, as the home screen where it is one, and ends this process so the new one starts clean. */
internal fun restartLounge(activity: Activity) {
    val open = reopenIntent(activity) ?: Intent.makeRestartActivityTask(activity.componentName)
    activity.startActivity(open.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK))
    tv.lounge.platform.StartGuard.settled(activity)
    Runtime.getRuntime().exit(0)
}
