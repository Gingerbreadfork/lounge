package tv.lounge.feature.home

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.tv.material3.Text
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import tv.lounge.design.ButtonKind
import tv.lounge.design.Dimens
import tv.lounge.design.LoungeButton
import tv.lounge.design.LoungeTheme
import tv.lounge.design.R as DesignR
import tv.lounge.update.InstallPath
import tv.lounge.update.UpdateManager
import tv.lounge.update.UpdateState
import tv.lounge.feature.home.tv.label

/** Why the home could not start. [Crashed] is a build held back after closing by itself at each of its last starts. */
enum class RecoveryReason { Storage, StorageFull, Crashed, Other }

/** Another home screen on the TV, such as the stock launcher Lounge replaced. */
data class OtherHome(val packageName: String, val label: String, val enabled: Boolean)

/** What did not open when asked: the TV's settings, or another home screen. */
private sealed interface Stuck {
    data object Settings : Stuck
    data class Home(val label: String) : Stuck
}

/**
 * Shown in place of the home when the core will not open, so the TV is never left without a way
 * on: try again, start fresh, look for a newer build through [updates], or leave for the TV's
 * settings or another home. [report] gives a link to a filled-in report, shown as a code to scan.
 */
@Composable
fun RecoveryScreen(
    reason: RecoveryReason,
    otherHomes: List<OtherHome>,
    updates: UpdateManager,
    onTryAgain: suspend (fresh: Boolean) -> Unit,
    onOpenSettings: () -> Boolean,
    onOtherHome: (OtherHome) -> Boolean,
    report: (suspend () -> String?)? = null,
) {
    val colors = LoungeTheme.colors
    val type = LoungeTheme.typography
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    var failedAttempts by remember { mutableIntStateOf(0) }
    var confirmFresh by remember { mutableStateOf(false) }
    var stuck by remember { mutableStateOf<Stuck?>(null) }
    val first = remember { FocusRequester() }
    LaunchedEffect(Unit) { first.requestWhenReady() }
    val activity = LocalContext.current as? android.app.Activity
    val update by updates.state.collectAsStateWithLifecycle()
    // A look made before this screen came up says nothing of what there is now.
    val shownAtMs = remember { System.currentTimeMillis() }
    // What the updater says before it hands over to one of Android's screens.
    var updateHint by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(updates) { updates.hints.collect { updateHint = it } }
    // A full TV says what is wrong by itself. Anything else is worth a report. The code is made
    // off the main thread, and a fault in making it leaves the screen without one.
    val code by produceState<Qr?>(null, report, reason) {
        value = if (reason == RecoveryReason.StorageFull) null else withContext(Dispatchers.Default) { runCatching { report?.invoke()?.let { Qr.of(it.toByteArray()) } }.getOrNull() }
    }
    // Buttons stay enabled while an attempt runs, so focus never falls off the one just pressed.
    fun attempt(fresh: Boolean) {
        if (busy) return
        busy = true
        scope.launch {
            try {
                onTryAgain(fresh)
            } finally {
                busy = false
                confirmFresh = false
                failedAttempts++
            }
        }
    }
    Box(
        Modifier
            .fillMaxSize()
            .background(colors.velvet)
            .padding(horizontal = Dimens.safeX, vertical = Dimens.safeY)
            .focusGroup(),
        contentAlignment = Alignment.CenterStart,
    ) {
        code?.let { ReportCode(it, Modifier.align(Alignment.CenterEnd)) }
        Column(Modifier.width(1100.dp), verticalArrangement = Arrangement.spacedBy(28.dp)) {
            // A heading and a live region: TalkBack says it as the screen comes up.
            Text(stringResource(R.string.recovery_title), style = type.displayL, color = colors.limelight, modifier = Modifier.semantics { heading(); liveRegion = LiveRegionMode.Polite })
            Text(
                stringResource(
                    when (reason) {
                        RecoveryReason.StorageFull -> R.string.recovery_storage_full
                        RecoveryReason.Storage -> R.string.recovery_storage
                        RecoveryReason.Crashed -> R.string.recovery_crashed
                        RecoveryReason.Other -> R.string.recovery_other
                    },
                ),
                style = type.body,
                color = colors.limelight,
            )
            Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                LoungeButton(label = stringResource(if (busy) R.string.recovery_opening else DesignR.string.common_try_again), onClick = { attempt(fresh = false) }, focusRequester = first)
                // A build that closes by itself is not mended by setting its saved layout aside.
                if (reason != RecoveryReason.StorageFull && reason != RecoveryReason.Crashed) {
                    // One button that changes, rather than two, so the confirmation keeps focus.
                    LoungeButton(
                        label = stringResource(if (confirmFresh) R.string.recovery_start_fresh_confirm else R.string.recovery_start_fresh),
                        onClick = { if (confirmFresh) attempt(fresh = true) else confirmFresh = true },
                        kind = if (confirmFresh) ButtonKind.Primary else ButtonKind.Secondary,
                        light = if (confirmFresh) colors.ember else colors.houselight,
                    )
                }
                LoungeButton(
                    label = stringResource(R.string.recovery_settings),
                    onClick = { stuck = if (onOpenSettings()) null else Stuck.Settings },
                    kind = ButtonKind.Secondary,
                )
            }
            if (reason == RecoveryReason.Crashed || reason == RecoveryReason.Other) {
                LoungeButton(
                    label = updateLabel(update),
                    onClick = {
                        updateHint = null
                        when (update) {
                            is UpdateState.Idle, is UpdateState.UpToDate -> updates.checkNow()
                            else -> activity?.let { updates.interact(it, scope) }
                        }
                    },
                    kind = ButtonKind.Secondary,
                )
            }
            if (otherHomes.isNotEmpty()) {
                Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                    for (home in otherHomes) {
                        LoungeButton(
                            label = stringResource(if (home.enabled) R.string.recovery_open_home else R.string.recovery_turn_home_on, home.label),
                            onClick = { stuck = if (onOtherHome(home)) null else Stuck.Home(home.label) },
                            kind = ButtonKind.Secondary,
                        )
                    }
                }
            }
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                if (failedAttempts > 0 && !busy) Text(stringResource(R.string.recovery_still_wont_open), style = type.meta, color = colors.dust)
                when (val s = stuck) {
                    Stuck.Settings -> Text(stringResource(R.string.recovery_settings_stuck), style = type.meta, color = colors.dust)
                    is Stuck.Home -> Text(stringResource(R.string.recovery_home_stuck, s.label), style = type.meta, color = colors.dust)
                    null -> Unit
                }
                when (val u = update) {
                    is UpdateState.UpToDate -> if (reason == RecoveryReason.Crashed && u.checkedAtMs >= shownAtMs) Text(stringResource(R.string.recovery_no_update), style = type.meta, color = colors.dust)
                    is UpdateState.Failed -> Text(u.message, style = type.meta, color = colors.dust)
                    else -> Unit
                }
                updateHint?.let { Text(it, style = type.meta, color = colors.dust) }
            }
        }
    }
}

/**
 * A code that opens a report of this start on a phone, with a line on what it holds. It is drawn
 * dark on light in whole pixels, as a phone's camera reads it best.
 */
@Composable
private fun ReportCode(code: Qr, modifier: Modifier = Modifier) {
    val colors = LoungeTheme.colors
    val type = LoungeTheme.typography
    val title = stringResource(R.string.recovery_report_title)
    // Larger text under the code leaves it less room.
    val side = if (LocalDensity.current.fontScale > 1.2f) REPORT_CODE_SMALL else REPORT_CODE
    Column(modifier.width(REPORT_CODE), verticalArrangement = Arrangement.spacedBy(16.dp)) {
        Canvas(
            Modifier
                .size(side)
                .clip(RoundedCornerShape(16.dp))
                .background(colors.limelight)
                .semantics { contentDescription = title },
        ) {
            // The standard asks for four clear modules around a code.
            val across = code.size + 8
            val module = kotlin.math.floor(size.minDimension / across)
            val start = kotlin.math.floor((size.minDimension - module * across) / 2f) + module * 4
            for (y in 0 until code.size) {
                var x = 0
                while (x < code.size) {
                    if (!code[x, y]) {
                        x++
                        continue
                    }
                    val from = x
                    while (x < code.size && code[x, y]) x++
                    drawRect(colors.velvet, Offset(start + from * module, start + y * module), Size((x - from) * module, module))
                }
            }
        }
        Text(title, style = type.title, color = colors.limelight, modifier = Modifier.semantics { heading() })
        Text(stringResource(R.string.recovery_report_about), style = type.meta, color = colors.dust)
    }
}

/** How wide and tall the report's code is, and how wide beside larger text. */
private val REPORT_CODE = 540.dp
private val REPORT_CODE_SMALL = 460.dp

/** What the update button does next, for where the updater stands. */
@Composable
private fun updateLabel(state: UpdateState): String = when (state) {
    UpdateState.Checking -> stringResource(R.string.updates_word_checking)
    is UpdateState.Available -> stringResource(R.string.updates_get, state.release.version)
    is UpdateState.Downloading -> stringResource(R.string.updates_downloading, state.release.version)
    is UpdateState.Ready -> if (state.path == InstallPath.NeedsPermission) stringResource(R.string.updates_allow_install) else stringResource(R.string.updates_install, state.release.version)
    is UpdateState.NeedsConfirmation -> stringResource(R.string.updates_install, state.release.version)
    is UpdateState.Installing -> stringResource(R.string.updates_installing, state.release.version)
    is UpdateState.Failed -> state.release?.let { stringResource(R.string.updates_get, it.version) } ?: stringResource(R.string.recovery_look_for_update)
    is UpdateState.Idle, is UpdateState.UpToDate -> stringResource(R.string.recovery_look_for_update)
}
