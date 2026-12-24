package tv.lounge.feature.home.about

import android.app.Activity
import android.content.res.Resources
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.tv.material3.Text
import kotlin.math.roundToInt
import kotlinx.coroutines.launch
import tv.lounge.core.UpdateNotice
import tv.lounge.design.Hairline
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.design.R as DesignR
import tv.lounge.design.Words
import tv.lounge.update.InstallPath
import tv.lounge.update.Next
import tv.lounge.update.UpdateManager
import tv.lounge.update.UpdateMode
import tv.lounge.update.UpdateState
import tv.lounge.feature.home.R
import tv.lounge.feature.home.settings.SettingsGlyphs
import tv.lounge.feature.home.sheets.SheetHeading
import tv.lounge.feature.home.sheets.SheetRow
import tv.lounge.feature.home.sheets.WHOLE

/** A word or two for where the updater stands: the text, and the version that fills its place when it has one. */
data class UpdateWord(@StringRes val text: Int, val version: String? = null)

@Composable
fun UpdateWord.shown(): String = if (version == null) stringResource(text) else stringResource(text, version)

/** The one word the Settings row shows for the updater. */
fun updateStatusWord(state: UpdateState, mode: UpdateMode): UpdateWord = when (state) {
    UpdateState.Checking -> UpdateWord(R.string.updates_word_checking)
    is UpdateState.Available -> UpdateWord(R.string.updates_word_available, state.release.version.toString())
    is UpdateState.Downloading -> UpdateWord(R.string.updates_word_downloading)
    is UpdateState.Ready, is UpdateState.NeedsConfirmation -> UpdateWord(R.string.updates_word_ready, state.release?.version.toString())
    is UpdateState.Installing -> UpdateWord(R.string.updates_word_installing)
    is UpdateState.Failed -> UpdateWord(R.string.updates_word_problem)
    is UpdateState.UpToDate -> UpdateWord(R.string.updates_word_up_to_date)
    is UpdateState.Idle -> UpdateWord(if (mode == UpdateMode.Off) R.string.updates_word_manual else DesignR.string.common_on)
}

/** What the home says of a new version. [unread] is this version when it came as an update and its notes have not been opened. */
internal fun updateNotice(state: UpdateState, mode: UpdateMode, unread: String?): UpdateNotice? {
    val waiting = state.release?.version?.toString()
    return when {
        waiting != null && mode == UpdateMode.Tell && (state is UpdateState.Available || (state as? UpdateState.Failed)?.next == Next.WhenAsked) -> UpdateNotice.Available(waiting)
        waiting != null && waitsForPress(state, mode) -> UpdateNotice.Ready(waiting)
        else -> unread?.let { UpdateNotice.Installed(it) }
    }
}

/** Whether a downloaded update goes in only once the person says so. */
private fun waitsForPress(state: UpdateState, mode: UpdateMode): Boolean =
    state is UpdateState.NeedsConfirmation || (state is UpdateState.Ready && (mode == UpdateMode.Tell || state.path == InstallPath.NeedsPermission))

@StringRes
private fun modeName(mode: UpdateMode): Int = when (mode) {
    UpdateMode.Install -> R.string.updates_mode_install
    UpdateMode.Tell -> R.string.updates_mode_tell
    UpdateMode.Off -> DesignR.string.common_off
}

/** When the last check was, as a line: [ms] is its time, and nothing or less means there has been none. */
private fun checked(resources: Resources, ms: Long): String =
    if (ms <= 0) resources.getString(R.string.updates_checked_never) else resources.getString(R.string.updates_checked_ago, Words.ago(resources, System.currentTimeMillis() - ms))

/** The row under the check: what a press does next, or what is being done. */
private class NextStep(
    val icon: ImageVector,
    val title: String,
    val value: String? = null,
    val waitsForPress: Boolean = true,
    /** A press opens Android's list of apps allowed to install. */
    val leavesForPermission: Boolean = false,
    /** Lounge is about to close for its update. */
    val closes: Boolean = false,
)

@Composable
private fun nextStep(state: UpdateState): NextStep? = when (state) {
    is UpdateState.Available -> NextStep(SettingsGlyphs.Download, stringResource(R.string.updates_get, state.release.version), stringResource(R.string.updates_download))
    is UpdateState.Downloading ->
        NextStep(SettingsGlyphs.Download, stringResource(R.string.updates_downloading, state.release.version), stringResource(R.string.updates_percent, (state.progress * 100).roundToInt()), waitsForPress = false)
    is UpdateState.Ready -> if (state.path == InstallPath.NeedsPermission) {
        NextStep(LoungeIcons.Settings, stringResource(R.string.updates_allow_install), stringResource(DesignR.string.common_open), leavesForPermission = true)
    } else {
        NextStep(SettingsGlyphs.Download, stringResource(R.string.updates_install, state.release.version), stringResource(if (state.path == InstallPath.Confirm) R.string.updates_confirm else R.string.updates_now), closes = true)
    }
    is UpdateState.NeedsConfirmation -> NextStep(SettingsGlyphs.Download, stringResource(R.string.updates_install, state.release.version), stringResource(R.string.updates_confirm), closes = true)
    is UpdateState.Installing -> NextStep(SettingsGlyphs.Download, stringResource(R.string.updates_installing, state.release.version), waitsForPress = false, closes = true)
    is UpdateState.Failed -> NextStep(LoungeIcons.Refresh, stringResource(DesignR.string.common_try_again), state.release?.let { "Lounge ${it.version}" })
    else -> null
}

/** Updates, from Settings: where Lounge stands against its releases and what, if anything, needs a press. */
@Composable
fun UpdatesSheet(updates: UpdateManager, onNotes: (String) -> Unit, firstFocus: FocusRequester, fromNotes: Boolean = false, onPowerSetup: (() -> Unit)? = null) {
    val colors = LoungeTheme.colors
    val context = LocalContext.current
    val resources = LocalResources.current
    val scope = rememberCoroutineScope()
    val state by updates.state.collectAsStateWithLifecycle()
    val mode by updates.mode.collectAsStateWithLifecycle()
    val activity = context as? Activity
    fun act() { activity?.let { updates.interact(it, scope) } }

    // What OK says first on a row that opens Android's list of apps allowed to install.
    val installHint = stringResource(R.string.updates_install_hint)
    val reopens = remember(state) { updates.sureToReopen() }
    SheetHeading(stringResource(R.string.updates_title))
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        SheetRow(
            icon = LoungeIcons.Info,
            title = "Lounge ${updates.currentVersion}",
            value = if (state is UpdateState.Idle) stringResource(R.string.updates_not_checked) else updateStatusWord(state, mode).shown(),
            accent = when (state) {
                is UpdateState.UpToDate -> colors.signal
                is UpdateState.Failed -> colors.ember
                else -> colors.dust
            },
            subtitle = when (val s = state) {
                is UpdateState.UpToDate -> checked(resources, s.checkedAtMs)
                is UpdateState.Idle -> stringResource(R.string.updates_press_to_check)
                is UpdateState.Failed -> s.message
                else -> null
            },
            subtitleLines = WHOLE,
            onClick = updates::checkNow,
            focusRequester = firstFocus.takeIf { !fromNotes || state.release == null },
        )
        SheetRow(
            icon = SettingsGlyphs.Clock,
            title = stringResource(R.string.updates_new_versions),
            value = stringResource(modeName(mode)),
            accent = if (mode == UpdateMode.Off) colors.dust else colors.signal,
            onClick = { updates.setMode(UpdateMode.entries[(mode.ordinal + 1) % UpdateMode.entries.size]) },
            onCycle = { step -> updates.setMode(UpdateMode.entries[(mode.ordinal + step).mod(UpdateMode.entries.size)]) },
        )
        // One row whose words change with each step, so it keeps focus from the download to the install.
        nextStep(state)?.let { step ->
            SheetRow(
                icon = step.icon,
                title = step.title,
                value = step.value,
                subtitle = when {
                    step.leavesForPermission -> installHint
                    step.closes && !reopens -> stringResource(R.string.updates_closes_hint)
                    else -> null
                },
                subtitleLines = WHOLE,
                accent = if (step.waitsForPress && state !is UpdateState.Failed) colors.houselight else colors.dust,
                onClick = { if (step.waitsForPress) act() },
            )
        }
        // What the waiting release brings opens whole from here, before it is installed.
        state.release?.let { r ->
            val summary = r.summary(1)
            if (summary.isNotEmpty()) {
                SheetRow(
                    icon = LoungeIcons.Info,
                    title = stringResource(R.string.updates_whats_new, r.version),
                    subtitle = summary,
                    subtitleLines = 3,
                    onClick = { onNotes(r.version.toString()) },
                    focusRequester = firstFocus.takeIf { fromNotes },
                )
            }
        }
        Spacer(Modifier.height(16.dp))
        Hairline(Modifier.fillMaxWidth())
        Spacer(Modifier.height(8.dp))
        val path = updates.currentPath()
        val how = when (mode) {
            UpdateMode.Tell -> R.string.updates_how_tell
            UpdateMode.Off -> R.string.updates_how_off
            UpdateMode.Install -> when (path) {
                InstallPath.Silent -> R.string.updates_how_silent
                InstallPath.PowerSetup -> R.string.updates_how_power_setup
                InstallPath.Confirm -> R.string.updates_how_confirm
                InstallPath.NeedsPermission -> R.string.updates_how_needs_permission
            }
        }
        Text(stringResource(how), style = LoungeTheme.typography.caption, color = colors.dust, modifier = Modifier.padding(horizontal = 16.dp))
        if (path == InstallPath.Confirm && mode != UpdateMode.Install) {
            Spacer(Modifier.height(8.dp))
            Text(stringResource(R.string.updates_how_confirm_short), style = LoungeTheme.typography.caption, color = colors.dust, modifier = Modifier.padding(horizontal = 16.dp))
        }
        if (path == InstallPath.NeedsPermission) {
            Spacer(Modifier.height(8.dp))
            SheetRow(icon = LoungeIcons.Settings, title = stringResource(R.string.updates_allow_install), subtitle = installHint, onClick = { activity?.let { updates.askForInstallPermission(it, scope) } })
            // The other way the words above name.
            onPowerSetup?.let {
                Spacer(Modifier.height(8.dp))
                SheetRow(icon = LoungeIcons.Power, title = stringResource(DesignR.string.common_power_setup), onClick = it)
            }
        }
    }
}
