package tv.lounge.feature.home

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Text
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import tv.lounge.core.CoreClient
import tv.lounge.core.PluginInfo
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.design.R as DesignR
import tv.lounge.design.sounds
import tv.lounge.platform.Prefs

/** The plugin that answers Ask AI: the one turned on, or the one Lounge comes with. */
internal fun assistantOf(plugins: List<PluginInfo>): PluginInfo? {
    val able = plugins.filter { ASSISTANT_KIND in it.kinds }
    return able.firstOrNull { it.enabled && it.configured } ?: able.firstOrNull { it.enabled } ?: able.firstOrNull { it.id == ASK_PLUGIN } ?: able.firstOrNull()
}

/** Whether Ask AI can answer: a plugin for it is on and has what it needs. */
internal fun askReady(plugins: List<PluginInfo>): Boolean = plugins.any { ASSISTANT_KIND in it.kinds && it.enabled && it.configured }

/**
 * Ask AI in Settings. It is off until turned on here, which turns on the plugin that reaches the
 * AI model, and it says where the questions go. What it may do beyond finding and opening things
 * is one switch each.
 */
@Composable
internal fun AskSheet(core: CoreClient, prefs: Prefs, ui: Prefs.UiPrefs, onModel: (String) -> Unit, firstFocus: FocusRequester, cameFrom: Overlay?) {
    val colors = LoungeTheme.colors
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val sounds = LoungeTheme.sounds
    var plugin by remember { mutableStateOf<PluginInfo?>(null) }
    var loaded by remember { mutableStateOf(false) }
    WhileStarted {
        while (true) {
            plugin = withContext(Dispatchers.IO) { assistantOf(core.plugins()) }
            loaded = true
            delay(1500)
        }
    }
    val canListen = remember { listensHere(context) || voiceInputIntent(context, null) != null }
    val on = stringResource(DesignR.string.common_on)
    val off = stringResource(DesignR.string.common_off)
    val fromModel = cameFrom is Overlay.PluginDetail

    SheetHeading(stringResource(R.string.ask_title), stringResource(R.string.ask_sheet_subtitle))
    if (!loaded) return
    val p = plugin
    if (p == null) {
        Text(stringResource(R.string.ask_no_plugin), style = LoungeTheme.typography.meta, color = colors.dust)
        return
    }
    val enabled = p.enabled
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        SheetRow(
            icon = LoungeIcons.Mic,
            title = stringResource(R.string.ask_title),
            subtitle = stringResource(
                when {
                    !canListen -> R.string.ask_cant_listen
                    enabled -> R.string.ask_row_about_on
                    else -> R.string.ask_row_about_off
                },
            ),
            subtitleLines = WHOLE,
            value = if (enabled) on else off,
            accent = if (enabled) colors.signal else colors.dust,
            onClick = {
                sounds?.tick()
                scope.launch {
                    withContext(Dispatchers.IO) { core.setPluginEnabled(p.id, !enabled) }
                    plugin = withContext(Dispatchers.IO) { assistantOf(core.plugins()) }
                    // Turned on with nowhere to ask yet, the next step is saying where.
                    if (!enabled && !p.configured) onModel(p.id)
                }
            },
            focusRequester = firstFocus.takeIf { !fromModel },
        )
        val problem = p.lastError?.takeIf { enabled }
        SheetRow(
            icon = SettingsGlyphs.Plugin,
            title = stringResource(R.string.ask_model_title),
            subtitle = problem ?: stringResource(R.string.ask_model_about),
            subtitleLines = WHOLE,
            value = stringResource(
                when {
                    !p.configured -> R.string.ask_model_not_set
                    problem != null -> R.string.plugins_status_problem
                    else -> R.string.ask_model_set
                },
            ),
            accent = when {
                !p.configured -> colors.houselight
                problem != null -> colors.ember
                enabled -> colors.signal
                else -> colors.dust
            },
            onClick = { onModel(p.id) },
            focusRequester = firstFocus.takeIf { fromModel },
        )
    }
    SheetGroup(stringResource(R.string.ask_may_group))
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        @Composable
        fun switch(icon: ImageVector, title: Int, about: Int, isOn: Boolean, set: suspend Prefs.(Boolean) -> Unit) = SheetRow(
            icon = icon,
            title = stringResource(title),
            subtitle = stringResource(about),
            subtitleLines = WHOLE,
            value = if (isOn) on else off,
            accent = if (isOn) colors.signal else colors.dust,
            onClick = {
                sounds?.tick()
                scope.launch { prefs.set(!isOn) }
            },
        )
        switch(SettingsGlyphs.Scene, R.string.ask_switches_title, R.string.ask_switches_about, ui.askSwitches) { setAskSwitches(it) }
        switch(LoungeIcons.Tv, R.string.ask_tv_title, R.string.ask_tv_about, ui.askTv) { setAskTv(it) }
        switch(LoungeIcons.Volume, R.string.ask_aloud_title, R.string.ask_aloud_about, ui.askAloud) { setAskAloud(it) }
    }
    SheetFootnote(stringResource(R.string.ask_footnote_off), stringResource(R.string.ask_footnote_sent), stringResource(R.string.ask_footnote_wrong))
}
