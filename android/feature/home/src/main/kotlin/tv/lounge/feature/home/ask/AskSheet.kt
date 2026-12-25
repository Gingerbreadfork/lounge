package tv.lounge.feature.home.ask

import android.content.Context
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Text
import java.util.Locale
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import tv.lounge.core.AskStatus
import tv.lounge.core.CoreClient
import tv.lounge.core.PluginInfo
import tv.lounge.core.PluginSheet
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.design.R as DesignR
import tv.lounge.design.sounds
import tv.lounge.platform.Prefs
import tv.lounge.feature.home.Overlay
import tv.lounge.feature.home.R
import tv.lounge.feature.home.WhileStarted
import tv.lounge.feature.home.search.listensHere
import tv.lounge.feature.home.search.voiceInputIntent
import tv.lounge.feature.home.settings.SettingsGlyphs
import tv.lounge.feature.home.sheets.SheetFootnote
import tv.lounge.feature.home.sheets.SheetGroup
import tv.lounge.feature.home.sheets.SheetHeading
import tv.lounge.feature.home.sheets.SheetMemory
import tv.lounge.feature.home.sheets.SheetRow
import tv.lounge.feature.home.sheets.WHOLE
import tv.lounge.feature.home.title

/** Whether a plugin's only job is answering Ask AI, so it is on only while Ask AI is. */
private fun PluginInfo.onlyAnswers(): Boolean = kinds.all { it == ASSISTANT_KIND }

/**
 * The plugins that could answer Ask AI now: those made for it, and any other that is on and set
 * up, such as one for a home that has an assistant of its own. The one Lounge comes with is first.
 */
internal fun answerers(plugins: List<PluginInfo>): List<PluginInfo> =
    plugins.filter { ASSISTANT_KIND in it.kinds && (it.onlyAnswers() || (it.enabled && it.configured)) }.sortedBy { it.id != ASK_PLUGIN }

/** Whether Ask AI is on: a plugin has been chosen to answer and is itself on. */
internal fun askOn(status: AskStatus, plugins: List<PluginInfo>): Boolean = answerers(plugins).any { it.id == status.plugin && it.enabled }

/** The sheet each assistant last described for choosing a model, by plugin. */
private val lastChoice = HashMap<String, PluginSheet>()

/**
 * Ask AI in Settings. It is off until turned on here, which chooses the plugin that answers, and
 * it says where the questions go. What it may do beyond finding and opening things is one switch
 * each.
 */
@Composable
internal fun AskSheet(
    core: CoreClient,
    prefs: Prefs,
    ui: Prefs.UiPrefs,
    onModel: (String) -> Unit,
    onChoose: (String) -> Unit,
    firstFocus: FocusRequester,
    cameFrom: Overlay?,
    memory: SheetMemory = remember { SheetMemory() },
    /** Whether the TV can read aloud in a language, or null where it cannot be known. */
    voiceFor: suspend (Context, Locale) -> Boolean? = ::hasVoice,
) {
    val colors = LoungeTheme.colors
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val sounds = LoungeTheme.sounds
    // Who would answer if Ask AI were turned on, chosen while it is off.
    var picked by remember { mutableStateOf<String?>(null) }
    suspend fun read() {
        val (plugins, chosen) = withContext(Dispatchers.IO) { core.plugins() to core.askStatus() }
        memory.plugins = plugins
        memory.askStatus = chosen
    }
    WhileStarted {
        while (true) {
            read()
            delay(1500)
        }
    }
    val canListen = remember { listensHere(context) || voiceInputIntent(context, null) != null }
    val on = stringResource(DesignR.string.common_on)
    val off = stringResource(DesignR.string.common_off)
    val fromModel = cameFrom is Overlay.PluginDetail
    val fromChoice = cameFrom is Overlay.PluginSheet

    SheetHeading(stringResource(R.string.ask_title), stringResource(R.string.ask_sheet_subtitle))
    val able = remember(memory.plugins) { memory.plugins?.let(::answerers) } ?: return
    val status = memory.askStatus ?: return
    val p = able.firstOrNull { it.id == status.plugin && it.enabled } ?: able.firstOrNull { it.id == picked } ?: able.firstOrNull()
    if (p == null) {
        Text(stringResource(R.string.ask_no_plugin), style = LoungeTheme.typography.meta, color = colors.dust)
        return
    }
    val enabled = p.id == status.plugin && p.enabled
    /** Has [plugin] answer from now on, and lets go of [before] when answering was all it did. */
    suspend fun answerWith(plugin: PluginInfo, before: PluginInfo?) = withContext(Dispatchers.IO) {
        core.setAskPlugin(plugin.id)
        if (!plugin.enabled) core.setPluginEnabled(plugin.id, true)
        if (before != null && before.id != plugin.id && before.onlyAnswers()) core.setPluginEnabled(before.id, false)
    }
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
                    if (enabled) {
                        withContext(Dispatchers.IO) {
                            core.setAskPlugin(null)
                            if (p.onlyAnswers()) core.setPluginEnabled(p.id, false)
                        }
                    } else {
                        answerWith(p, null)
                    }
                    read()
                    // Turned on with nowhere to ask yet, the next step is saying where.
                    if (!enabled && !p.configured) onModel(p.id)
                }
            },
            focusRequester = firstFocus.takeIf { !fromModel && !fromChoice },
        )
        // More than one plugin can answer once a home with an assistant of its own is connected.
        if (able.size > 1) {
            SheetRow(
                icon = LoungeIcons.Refresh,
                title = stringResource(R.string.ask_answerer_title),
                subtitle = stringResource(R.string.ask_answerer_about),
                subtitleLines = WHOLE,
                value = p.name,
                accent = if (enabled) colors.signal else colors.dust,
                onClick = {
                    sounds?.tick()
                    val next = able[(able.indexOf(p) + 1) % able.size]
                    picked = next.id
                    scope.launch {
                        if (enabled) answerWith(next, p)
                        read()
                        if (enabled && !next.configured) onModel(next.id)
                    }
                },
            )
        }
        val problem = p.lastError?.takeIf { enabled }
        SheetRow(
            icon = SettingsGlyphs.Plugin,
            title = p.name,
            subtitle = problem ?: stringResource(if (p.id == ASK_PLUGIN) R.string.ask_model_about else R.string.ask_plugin_about),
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
        // A plugin that can list who or what answers describes a sheet for choosing between them.
        // What it last described shows at once, so focus coming back from that sheet has its row to land on.
        val choice by produceState(lastChoice[p.id].takeIf { enabled && p.configured }, p.id, enabled && p.configured, p.lastRefreshMs) {
            value = if (enabled && p.configured) withContext(Dispatchers.IO) { core.pluginSheet(p.id, ASK_MODEL_SHEET).getOrNull() } else null
            value?.let { lastChoice[p.id] = it } ?: lastChoice.remove(p.id)
        }
        choice?.let { sheet ->
            SheetRow(
                icon = SettingsGlyphs.Cog,
                title = sheet.title,
                subtitle = sheet.subtitle ?: stringResource(R.string.ask_choose_about),
                subtitleLines = WHOLE,
                onClick = { onChoose(p.id) },
                focusRequester = firstFocus.takeIf { fromChoice },
            )
        }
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
        // A service that answers alone is offered none of this TV's tools, so there is nothing to allow it.
        if (!p.answersAlone) {
            switch(SettingsGlyphs.Scene, R.string.ask_switches_title, R.string.ask_switches_about, ui.askSwitches) { setAskSwitches(it) }
            switch(LoungeIcons.Tv, R.string.ask_tv_title, R.string.ask_tv_about, ui.askTv) { setAskTv(it) }
        }
        // Asked of the TV once the switch is on, so a TV that will stay silent says why.
        val locale = remember(ui.language) { ui.language?.let(Locale::forLanguageTag) ?: context.resources.configuration.locales[0] }
        val silent by produceState(false, ui.askAloud, locale) {
            value = ui.askAloud && voiceFor(context, locale) == false
        }
        switch(LoungeIcons.Volume, R.string.ask_aloud_title, if (silent) R.string.ask_aloud_no_voice else R.string.ask_aloud_about, ui.askAloud) { setAskAloud(it) }
        if (p.answersAlone) Text(stringResource(R.string.ask_alone_about, p.name), style = LoungeTheme.typography.meta, color = colors.dust)
    }
    SheetFootnote(
        stringResource(R.string.ask_footnote_off),
        if (p.answersAlone) stringResource(R.string.ask_footnote_sent_alone, p.name) else stringResource(R.string.ask_footnote_sent),
        stringResource(R.string.ask_footnote_wrong),
    )
}
