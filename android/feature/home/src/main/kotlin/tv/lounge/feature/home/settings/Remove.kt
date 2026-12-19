package tv.lounge.feature.home.settings

import android.content.Context
import android.content.res.Resources
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.tv.material3.Text
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.platform.Prefs
import tv.lounge.power.PowerAction
import tv.lounge.power.PowerSetup
import tv.lounge.power.PowerStatus
import tv.lounge.power.ShellResult
import tv.lounge.feature.home.R
import tv.lounge.feature.home.about.shown
import tv.lounge.feature.home.apps.requestUninstall
import tv.lounge.feature.home.kids.isSuspended
import tv.lounge.feature.home.kids.launchable
import tv.lounge.feature.home.screensaver.TvScreensaver
import tv.lounge.feature.home.screensaver.screensaverName
import tv.lounge.feature.home.sheets.SheetFootnote
import tv.lounge.feature.home.sheets.SheetHeading
import tv.lounge.feature.home.sheets.SheetRow
import tv.lounge.feature.home.sheets.WHOLE
import tv.lounge.feature.home.title

/** Opens Remove Lounge; Settings takes it this way to stay under its register limit. */
internal val LocalOpenRemove = compositionLocalOf<() -> Unit> { {} }

/** The row in Settings, About and updates that opens Remove Lounge. */
@Composable
internal fun RemoveSettingsRow(focusRequester: FocusRequester?) {
    SheetRow(
        icon = LoungeIcons.Trash,
        title = stringResource(R.string.remove_row_title),
        subtitle = stringResource(R.string.remove_row_subtitle),
        subtitleLines = WHOLE,
        onClick = LocalOpenRemove.current,
        focusRequester = focusRequester,
    )
}

/** One change Lounge made to the TV that would outlive it, and what puts it back. */
internal class PutBack(val id: String, val title: String, val detail: String, val run: suspend () -> Unit) {
    /** A home screen Power Setup switched off; without it back the TV has no home once Lounge is gone. */
    val isHome: Boolean get() = id.startsWith("home_on_")

    /** Left undone, the TV has no home screen, or apps nothing in Android's own settings can open again. */
    val mustGoFirst: Boolean get() = isHome || id == PowerSetup.KIDS_RELEASE
}

/** Whether uninstalling now must wait: something that must go first is left and nothing can put it back. */
internal fun mustPutBackFirst(steps: List<PutBack>, connected: Boolean): Boolean = !connected && steps.any { it.mustGoFirst }

/**
 * What Lounge changed that stays changed after it is uninstalled, in the order to put it back:
 * apps Kids mode still holds, home screens switched off, faster animations, and Lounge as the
 * screensaver. Reads settings and the package list, so call it off the main thread.
 */
internal suspend fun putBacks(context: Context, power: PowerSetup, prefs: Prefs): List<PutBack> {
    val resources = context.resources
    val steps = mutableListOf<PutBack>()
    val kept = prefs.all.first()
    // With no list on record while apps are held, as after Lounge's storage was cleared, any held app may be one of its own.
    val ours = if (kept.kidsHeld == true) kept.kidsHeldApps.ifEmpty { launchable(context).toSet() } else kept.kidsHeldApps
    val held = ours.filter { isSuspended(context, it) }
    if (held.isNotEmpty()) {
        steps += PutBack(
            PowerSetup.KIDS_RELEASE,
            resources.getString(R.string.remove_held_title),
            resources.getQuantityString(R.plurals.remove_held_detail, held.size, held.size),
        ) { power.hold(held, false)?.let { checked(resources, it) } }
    }
    power.giveBackHome().forEach { steps += it.asPutBack(power, resources) }
    if (power.isApplied(power.quickAnimations) == true) steps += power.normalAnimations.asPutBack(power, resources)
    if (screensaverName(power, context) == TvScreensaver.Lounge) {
        // Lounge's own is never the one before, whatever was saved.
        val before = prefs.previousScreensaver.first()?.takeUnless { it.contains(context.packageName) }
        steps += power.restoreScreensaver(before, prefs.previousScreensaverEnabled.first()).asPutBack(power, resources)
    }
    return steps
}

private fun PowerAction.asPutBack(power: PowerSetup, resources: Resources) = PutBack(id, title, detail) { checked(resources, power.run(this)) }

private fun checked(resources: Resources, result: ShellResult) {
    if (!result.ok) throw IllegalStateException(PowerSetup.failureSentence(resources, result.output))
}

internal sealed interface StepState {
    data object Running : StepState
    data object Done : StepState
    data class Failed(val reason: String) : StepState
}

/** What the TV was found to need: still reading, unreadable, or the steps left. */
internal sealed interface Found {
    data object Reading : Found
    data object Unreadable : Found
    data class Left(val steps: List<PutBack>) : Found
}

/**
 * Remove Lounge: puts back what Lounge changed on the TV through Power Setup, then hands over to
 * Android's own uninstall dialog. It will not uninstall while a home screen is still off or apps
 * are still held, since nothing on the TV could put those back afterwards.
 */
@Composable
internal fun RemoveSheet(
    power: PowerSetup,
    prefs: Prefs,
    onPowerSetup: () -> Unit,
    onHomeChanged: () -> Unit,
    firstFocus: FocusRequester,
) {
    val context = LocalContext.current
    val resources = LocalResources.current
    val scope = rememberCoroutineScope()
    val status by power.status.collectAsStateWithLifecycle()
    val connected = status is PowerStatus.Ready
    // Read again on return to Lounge, as from the TV's settings or a dismissed uninstall dialog.
    var reads by remember { mutableIntStateOf(0) }
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { reads++ }
    LaunchedEffect(reads) { runCatching { power.refresh() } }
    suspend fun read(): Found = withContext(Dispatchers.IO) {
        runCatching { putBacks(context, power, prefs) }.fold({ Found.Left(it) }, { Found.Unreadable })
    }
    var found by remember { mutableStateOf<Found>(Found.Reading) }
    LaunchedEffect(reads, connected) { found = read() }
    val states = remember { mutableStateMapOf<String, StepState>() }
    var working by remember { mutableStateOf(false) }
    // Every step seen in this visit, in the order first seen, so one that is done keeps its place and focus never loses its row.
    val seen = remember { mutableStateListOf<String>() }
    val latest = remember { mutableStateMapOf<String, PutBack>() }
    LaunchedEffect(found) {
        (found as? Found.Left)?.steps?.forEach {
            if (it.id !in seen) seen += it.id
            latest[it.id] = it
        }
    }

    /**
     * Runs [steps] in turn, stopping at the first failure, then reads the TV again: a step still
     * listed did not take. With [thenUninstall], Android's uninstall dialog opens once nothing is left.
     */
    fun run(steps: List<PutBack>, thenUninstall: Boolean) {
        if (working || steps.isEmpty()) return
        working = true
        scope.launch {
            try {
                for (step in steps) {
                    states[step.id] = StepState.Running
                    val failure = try {
                        power.finish { step.run() }
                        null
                    } catch (e: kotlinx.coroutines.CancellationException) {
                        throw e
                    } catch (e: Exception) {
                        e.message ?: resources.getString(R.string.remove_step_failed)
                    }
                    states[step.id] = if (failure == null) StepState.Done else StepState.Failed(failure)
                    if (failure != null) break
                }
                val after = read()
                found = after
                val left = (after as? Found.Left)?.steps
                left?.forEach { if (states[it.id] == StepState.Done) states[it.id] = StepState.Failed(resources.getString(R.string.remove_step_not_taken)) }
                if (steps.any { it.isHome }) onHomeChanged()
                if (thenUninstall && left?.isEmpty() == true) requestUninstall(context, context.packageName)
            } finally {
                working = false
            }
        }
    }

    val left = (found as? Found.Left)?.steps.orEmpty()
    RemoveContent(
        found = found,
        shown = seen.filter { id -> states[id] != null || left.any { it.id == id } }.mapNotNull { latest[it] },
        states = states,
        connected = connected,
        working = working,
        onGo = { run(left, thenUninstall = true) },
        onUninstall = { requestUninstall(context, context.packageName) },
        onReadAgain = { reads++ },
        // One step on its own, for anyone who wants to keep Lounge but undo this.
        onStep = { step -> if (connected && states[step.id] != StepState.Running) run(listOf(step), thenUninstall = false) },
        onPowerSetup = onPowerSetup,
        firstFocus = firstFocus,
    )
}

/** The one row at the top of the sheet, which changes its words as the sheet learns more. */
private enum class Top { Reading, Unreadable, Nothing, ConnectFirst, Go }

/** What the Remove Lounge sheet shows, given what is left to put back and how each step went. */
@Composable
internal fun RemoveContent(
    found: Found,
    /** The steps to list: those left, and those run in this visit. */
    shown: List<PutBack>,
    states: Map<String, StepState>,
    connected: Boolean,
    working: Boolean,
    onGo: () -> Unit,
    onUninstall: () -> Unit,
    onReadAgain: () -> Unit,
    onStep: (PutBack) -> Unit,
    onPowerSetup: () -> Unit,
    firstFocus: FocusRequester,
) {
    val colors = LoungeTheme.colors
    val left = (found as? Found.Left)?.steps
    val top = when {
        found == Found.Reading -> Top.Reading
        left == null -> Top.Unreadable
        left.isEmpty() -> Top.Nothing
        !connected -> Top.ConnectFirst
        else -> Top.Go
    }
    var confirming by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(top) { confirming = null }

    SheetHeading(stringResource(R.string.remove_title), stringResource(R.string.remove_subtitle))
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        // One row whatever it says, so focus stays on it as the state changes.
        val asking = confirming == "top"
        SheetRow(
            icon = when (top) {
                Top.ConnectFirst -> LoungeIcons.Power
                Top.Reading, Top.Unreadable -> LoungeIcons.Refresh
                else -> LoungeIcons.Trash
            },
            title = stringResource(
                when (top) {
                    Top.Reading -> R.string.remove_checking
                    Top.Unreadable -> R.string.remove_unreadable
                    Top.Nothing -> if (asking) R.string.remove_uninstall_confirm else R.string.remove_uninstall
                    Top.ConnectFirst -> R.string.remove_connect_first
                    Top.Go -> if (asking) R.string.remove_go_confirm else R.string.remove_go
                },
            ),
            titleColor = if (asking) colors.ember else colors.limelight,
            subtitle = when {
                top == Top.Unreadable -> stringResource(R.string.remove_unreadable_subtitle)
                top == Top.ConnectFirst -> stringResource(R.string.remove_connect_first_subtitle)
                working -> stringResource(R.string.remove_working)
                else -> null
            },
            subtitleLines = WHOLE,
            accent = if (top == Top.ConnectFirst) colors.houselight else colors.dust,
            modifier = Modifier.onFocusChanged { if (!it.isFocused && confirming == "top") confirming = null },
            focusRequester = firstFocus,
            onClick = {
                when (top) {
                    Top.Reading -> Unit
                    Top.Unreadable -> onReadAgain()
                    Top.ConnectFirst -> onPowerSetup()
                    Top.Nothing, Top.Go -> when {
                        working -> Unit
                        !asking -> confirming = "top"
                        else -> {
                            confirming = null
                            if (top == Top.Go) onGo() else onUninstall()
                        }
                    }
                }
            },
        )
        // Leaving animations or the screensaver as they are is safe; a TV without a home, or with apps held, is not.
        if (top == Top.ConnectFirst && left != null && !mustPutBackFirst(left, connected)) {
            val anyway = confirming == "anyway"
            SheetRow(
                icon = LoungeIcons.Trash,
                title = stringResource(if (anyway) R.string.remove_uninstall_anyway_confirm else R.string.remove_uninstall_anyway),
                titleColor = if (anyway) colors.ember else colors.limelight,
                subtitleLines = WHOLE,
                modifier = Modifier.onFocusChanged { if (!it.isFocused && confirming == "anyway") confirming = null },
                onClick = {
                    if (!anyway) {
                        confirming = "anyway"
                    } else {
                        confirming = null
                        onUninstall()
                    }
                },
            )
        }
    }

    if (top == Top.Nothing && shown.isEmpty()) {
        Spacer(Modifier.height(20.dp))
        Text(stringResource(R.string.remove_nothing), style = LoungeTheme.typography.caption, color = colors.dust)
    }
    if (shown.isNotEmpty()) {
        Spacer(Modifier.height(28.dp))
        Text(stringResource(R.string.remove_put_back_heading), style = LoungeTheme.typography.meta, color = colors.dust)
        Spacer(Modifier.height(8.dp))
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            shown.forEach { step ->
                val state = states[step.id]
                val failed = state as? StepState.Failed
                SheetRow(
                    icon = SettingsGlyphs.Home.takeIf { step.isHome } ?: LoungeIcons.Refresh,
                    title = step.title,
                    subtitle = step.detail,
                    subtitleLines = WHOLE,
                    value = stringResource(
                        when (state) {
                            StepState.Running -> R.string.remove_step_running
                            StepState.Done -> R.string.remove_step_done
                            is StepState.Failed -> R.string.remove_step_failed
                            null -> if (connected) R.string.remove_step_put_back else R.string.power_action_connect_first
                        },
                    ),
                    accent = when (state) {
                        StepState.Done -> colors.signal
                        is StepState.Failed -> colors.ember
                        StepState.Running -> colors.houselight
                        null -> colors.dust
                    },
                    onClick = { if (!working) onStep(step) },
                    lines = if (failed == null) null else ({ Text(failed.reason, style = LoungeTheme.typography.caption, color = colors.ember) }),
                )
            }
        }
    }
    if (shown.any { it.isHome }) {
        SheetFootnote(stringResource(R.string.remove_footnote_goes), stringResource(R.string.remove_footnote_keep))
    } else {
        SheetFootnote(stringResource(R.string.remove_footnote_goes))
    }
}
