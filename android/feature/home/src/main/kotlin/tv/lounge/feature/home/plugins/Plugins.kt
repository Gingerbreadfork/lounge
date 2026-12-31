package tv.lounge.feature.home.plugins

import android.content.res.Resources
import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.foundation.focusable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.tv.material3.Text
import coil3.compose.AsyncImage
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import tv.lounge.core.CoreClient
import tv.lounge.core.reason
import tv.lounge.core.PluginAsk
import tv.lounge.core.PluginInfo
import tv.lounge.core.PluginSettingInfo
import tv.lounge.core.PluginSettingOption
import tv.lounge.design.Hairline
import tv.lounge.design.LocalSwapSlotActive
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.design.R as DesignR
import tv.lounge.design.Words
import tv.lounge.design.focusRim
import tv.lounge.design.lightGlow
import tv.lounge.feature.home.Overlay
import tv.lounge.feature.home.PhoneTextInput
import tv.lounge.feature.home.R
import tv.lounge.feature.home.WhileStarted
import tv.lounge.feature.home.apps.nameOrder
import tv.lounge.feature.home.ask.ASSISTANT_KIND
import tv.lounge.feature.home.ask.line
import tv.lounge.feature.home.lineLength
import tv.lounge.feature.home.namesLanguage
import tv.lounge.feature.home.requestWhenReady
import tv.lounge.feature.home.settings.SettingsGlyphs
import tv.lounge.feature.home.settings.HomeNetworkRow
import tv.lounge.feature.home.sheets.LocalSheetBack
import tv.lounge.feature.home.sheets.SheetFootnote
import tv.lounge.feature.home.sheets.SheetHeading
import tv.lounge.feature.home.sheets.SheetMemory
import tv.lounge.feature.home.sheets.SheetRow
import tv.lounge.feature.home.sheets.WHOLE
import tv.lounge.feature.home.title
import tv.lounge.feature.home.tv.label

/** Installed plugins by name, each with its state. Selecting one opens its detail sheet. */
@Composable
internal fun PluginsSheet(core: CoreClient, onOpen: (String) -> Unit, firstFocus: FocusRequester, cameFrom: Overlay? = null, memory: SheetMemory = remember { SheetMemory() }) {
    val colors = LoungeTheme.colors
    val snapshot by core.snapshots.collectAsStateWithLifecycle()
    val language = namesLanguage()
    val plugins = remember(memory.plugins, language) { memory.plugins?.sortedWith(compareBy(nameOrder(language)) { it.name }) }
    // Each read waits on the core's lock, which a big refresh can hold, so the reads run off the main thread.
    WhileStarted {
        while (true) {
            memory.plugins = withContext(Dispatchers.IO) { core.plugins() }
            delay(2000)
        }
    }
    // A plugin wears its own icon, or that of the app on the TV it is for.
    val appIcons = remember(snapshot.allApps) { snapshot.allApps.mapNotNull { t -> t.iconPath?.let { t.id.removePrefix("app:") to it } }.toMap() }
    // The rows land after the sheet first asks for focus; a copy being swapped out leaves focus alone.
    val live = LocalSwapSlotActive.current
    LaunchedEffect(plugins != null) { if (plugins != null && live.value) firstFocus.requestWhenReady() }
    val list = plugins
    // Back from a plugin's page puts focus on that plugin, if it is still there.
    val returnTo = (cameFrom as? Overlay.PluginDetail)?.id?.takeIf { id -> list.orEmpty().any { it.id == id } }
    SheetHeading(stringResource(R.string.plugins_title), stringResource(R.string.plugins_subtitle))
    if (list == null) {
        Text(stringResource(R.string.plugins_loading), style = LoungeTheme.typography.meta, color = colors.dust)
    } else if (list.isEmpty()) {
        Text(stringResource(R.string.plugins_none), style = LoungeTheme.typography.meta, color = colors.dust)
    } else {
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            list.forEachIndexed { i, p ->
                val picture = p.iconPath ?: p.forApps.firstNotNullOfOrNull { appIcons[it] }
                SheetRow(
                    icon = if (picture == null) pluginGlyph(p) else null,
                    leading = picture?.let { path ->
                        { AsyncImage(model = path, contentDescription = null, contentScale = ContentScale.Fit, modifier = Modifier.size(28.dp).clip(RoundedCornerShape(7.dp))) }
                    },
                    title = p.name,
                    value = stringResource(statusWord(p)),
                    accent = statusColour(p),
                    onClick = { onOpen(p.id) },
                    focusRequester = if (p.id == returnTo || (returnTo == null && i == 0)) firstFocus else null,
                )
            }
        }
    }
    SheetFootnote(stringResource(R.string.plugins_footnote_reach), stringResource(R.string.plugins_footnote_more))
}

/** A glyph for what a plugin brings, for one with no icon and no app of its own on the TV. */
private fun pluginGlyph(p: PluginInfo): ImageVector = when {
    "epg" in p.kinds -> LoungeIcons.Guide
    "content" in p.kinds -> LoungeIcons.Play
    "screensaver" in p.kinds || "wallpaper" in p.kinds -> LoungeIcons.Frame
    "search" in p.kinds -> LoungeIcons.Search
    else -> SettingsGlyphs.Plugin
}

@StringRes
private fun statusWord(p: PluginInfo): Int = when {
    // A plugin waiting on the person is not a problem: a sign-in when there is a page or a code.
    p.enabled && p.ask != null -> if (p.ask?.link != null || p.ask?.code != null) R.string.plugins_status_sign_in else R.string.plugins_status_needs_setup
    p.lastError != null && p.enabled -> R.string.plugins_status_problem
    p.enabled -> R.string.plugins_status_on
    p.updateAsksToReach.isNotEmpty() -> R.string.plugins_status_held
    !p.configured -> R.string.plugins_status_needs_setup
    else -> R.string.plugins_status_off
}

@Composable
private fun statusColour(p: PluginInfo) = with(LoungeTheme.colors) {
    when {
        p.enabled && p.ask != null -> houselight
        p.enabled && p.lastError == null -> signal
        p.enabled -> ember
        p.updateAsksToReach.isNotEmpty() -> houselight
        else -> dust
    }
}

/**
 * One plugin: what it is, whether it runs, its settings as editable fields, its log. Built-in
 * plugins can be turned off but not removed. One that still needs setting up opens on its first
 * empty required field, and offers Turn on after the last one.
 */
@Composable
internal fun PluginDetailSheet(
    core: CoreClient,
    pluginId: String,
    onRemoved: () -> Unit,
    say: (String) -> Unit,
    onPowerSetup: () -> Unit,
    firstFocus: FocusRequester,
    memory: SheetMemory = remember { SheetMemory() },
) {
    val colors = LoungeTheme.colors
    val resources = LocalResources.current
    // Not opened on what was last read: a text field keeps the value it starts with.
    var info by remember { mutableStateOf<PluginInfo?>(null) }
    var loaded by remember { mutableStateOf(false) }
    /** Shows this plugin as it [now] is, here and in the lists behind. Null is one that has gone. */
    fun show(now: PluginInfo?) {
        info = now
        memory.plugins = memory.plugins?.let { all ->
            when {
                now == null -> all.filter { it.id != pluginId }
                all.any { it.id == pluginId } -> all.map { if (it.id == pluginId) now else it }
                else -> all + now
            }
        }
    }
    var showLog by remember { mutableStateOf(false) }
    var log by remember { mutableStateOf<List<String>?>(null) }
    var refreshAsked by remember { mutableStateOf<Long?>(null) }
    val scope = rememberCoroutineScope()
    // A switch waits for any setting still being written, so it sees what was just typed.
    val writes = remember { Mutex() }
    val fieldFocus = remember(pluginId) { HashMap<String, FocusRequester>() }
    // How often each setting's save has failed, so its field takes the same words again.
    val unkept = remember(pluginId) { mutableStateMapOf<String, Int>() }
    fun focusOf(key: String) = fieldFocus.getOrPut(key) { FocusRequester() }
    WhileStarted(pluginId) {
        while (true) {
            // Only this plugin is read, however many are installed.
            show(
                withContext(Dispatchers.IO) {
                    core.watchPlugin(pluginId)
                    core.plugin(pluginId)
                },
            )
            loaded = true
            if (showLog) log = withContext(Dispatchers.IO) { core.pluginLog(pluginId) }
            delay(1500)
        }
    }
    val live = LocalSwapSlotActive.current
    LaunchedEffect(loaded) { if (loaded && live.value) firstFocus.requestWhenReady() }
    if (!loaded) {
        Text(stringResource(R.string.plugins_loading), style = LoungeTheme.typography.meta, color = colors.dust)
        return
    }
    val p = info ?: run {
        SheetHeading(stringResource(R.string.plugins_gone_title), stringResource(R.string.plugins_gone_subtitle))
        SheetRow(icon = SettingsGlyphs.Plugin, title = stringResource(R.string.plugins_gone_back), onClick = onRemoved, focusRequester = firstFocus)
        return
    }

    val held = !p.enabled && p.updateAsksToReach.isNotEmpty()
    val missing = p.settings.firstOrNull { it.required && !it.hasValue }
    val startAtField = !p.enabled && !held && !p.configured && missing != null
    // Focus goes to the field first, since the row goes with what was saved, and the plugin is
    // read again at once so the row does not stay to be pressed twice.
    fun removeSaved(key: String) {
        scope.launch {
            focusOf(key).requestWhenReady()
            writes.withLock { withContext(Dispatchers.IO) { core.setPluginSetting(pluginId, key, null).map { core.plugin(pluginId) } } }
                .onSuccess(::show)
                .onFailure { say(it.reason) }
        }
    }

    val logFocus = remember { FocusRequester() }
    // The plugin is read again at once, so the row goes with the sign-in. The refresh that follows
    // counts from before the sign-out, as it may be over by the time the plugin is read.
    suspend fun signOut(name: String) {
        val asked = System.currentTimeMillis()
        writes.withLock { withContext(Dispatchers.IO) { core.signOutPlugin(pluginId).map { core.plugin(pluginId) } } }
            .onSuccess {
                refreshAsked = asked
                show(it)
                say(resources.getString(R.string.plugins_signed_out, name))
            }
            .onFailure { say(it.reason) }
    }

    /** Turns it on once every required setting is in; until then, takes focus to the one still empty. */
    fun switch(on: Boolean) {
        scope.launch {
            val now = writes.withLock {
                withContext(Dispatchers.IO) {
                    val fresh = core.plugin(pluginId)
                    if (fresh != null && (!on || fresh.configured)) core.setPluginEnabled(fresh.id, on)
                    core.plugin(pluginId)
                }
            }
            show(now)
            if (on && now != null && !now.enabled) now.settings.firstOrNull { it.required && !it.hasValue }?.let { focusOf(it.key).requestWhenReady() }
        }
    }

    SheetHeading(
        p.name,
        if (p.publisherName.isNotEmpty()) stringResource(R.string.plugins_version_by, p.version, p.publisherName) else stringResource(R.string.plugins_version, p.version),
    )
    if (p.description.isNotEmpty()) {
        Text(p.description, style = LoungeTheme.typography.meta, color = colors.dust)
        Spacer(Modifier.height(20.dp))
    }
    val ask = p.ask?.takeIf { p.enabled }
    when {
        held -> Text(stringResource(R.string.plugins_held, joined(p.updateAsksToReach)), style = LoungeTheme.typography.meta, color = colors.houselight)
        ask != null -> AskCard(ask)
        else -> StatusLine(p)
    }
    p.note?.let {
        Spacer(Modifier.height(8.dp))
        Text(it, style = LoungeTheme.typography.meta, color = colors.houselight)
    }
    Spacer(Modifier.height(20.dp))

    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        if (held) {
            SheetRow(
                icon = LoungeIcons.Power,
                title = stringResource(R.string.plugins_allow),
                subtitle = stringResource(R.string.plugins_allow_subtitle, joined(p.updateAsksToReach)),
                subtitleLines = WHOLE,
                accent = colors.houselight,
                onClick = { switch(true) },
                focusRequester = firstFocus,
            )
        } else {
            SheetRow(
                icon = LoungeIcons.Power,
                title = p.name,
                value = stringResource(if (p.enabled) DesignR.string.common_on else DesignR.string.common_off),
                accent = if (p.enabled) colors.signal else colors.dust,
                onClick = { switch(!p.enabled) },
                focusRequester = if (startAtField) null else firstFocus,
            )
        }
        HomeNetworkRow(needs = p.enabled && p.mayReachHome(), core, say, onPowerSetup)
        if (p.settings.isNotEmpty()) {
            Spacer(Modifier.height(8.dp))
            Text(stringResource(R.string.plugins_settings), style = LoungeTheme.typography.meta, color = colors.dust)
            p.settings.forEach { s ->
                SettingField(
                    setting = s,
                    focusRequester = focusOf(s.key),
                    // The page opens on the first field still to fill in.
                    alsoFocus = firstFocus.takeIf { startAtField && s.key == missing?.key },
                    // A value that was not kept is said, as the phone says it.
                    onCommit = { value ->
                        scope.launch {
                            writes.withLock { withContext(Dispatchers.IO) { core.setPluginSetting(p.id, s.key, value) } }.onFailure {
                                say(it.reason)
                                unkept[s.key] = (unkept[s.key] ?: 0) + 1
                            }
                        }
                    },
                    unkept = unkept[s.key] ?: 0,
                    onToggle = { on ->
                        scope.launch {
                            writes.withLock { withContext(Dispatchers.IO) { core.setPluginSetting(p.id, s.key, if (on) "true" else "false") } }.onFailure {
                                say(it.reason)
                                unkept[s.key] = (unkept[s.key] ?: 0) + 1
                            }
                        }
                    },
                )
                // A field left empty keeps what is saved, so taking a password away has a row of its own.
                if (s.hasValue && (s.kind == "password" || s.kind == "secret_url")) RemoveSaved { removeSaved(s.key) }
            }
            if (!p.enabled && !held) {
                SheetRow(
                    icon = LoungeIcons.Power,
                    title = stringResource(R.string.plugins_turn_on, p.name),
                    subtitle = missing?.let { stringResource(R.string.plugins_fill_in_first, it.label) },
                    accent = colors.houselight,
                    onClick = { switch(true) },
                )
            }
            Spacer(Modifier.height(8.dp))
        }
        if (p.enabled) {
            val refreshing = refreshAsked?.let { asked -> (p.lastRefreshMs ?: 0L) < asked && System.currentTimeMillis() - asked < 120_000 } == true
            val refreshFocus = remember { FocusRequester() }
            val offersCode = ask?.newCode == true
            val stillOffersCode by rememberUpdatedState(offersCode)
            var codeRowFocused by remember { mutableStateOf(false) }
            // The row goes once the code is taken; focus that was on it moves to its neighbour.
            LaunchedEffect(offersCode) {
                if (!offersCode && codeRowFocused) {
                    codeRowFocused = false
                    refreshFocus.requestWhenReady()
                }
            }
            SheetRow(
                icon = LoungeIcons.Refresh,
                title = stringResource(R.string.plugins_refresh),
                value = if (refreshing) stringResource(R.string.plugins_refreshing) else null,
                accent = if (refreshing) colors.houselight else colors.dust,
                onClick = { refreshAsked = System.currentTimeMillis(); core.refreshPlugin(p.id) },
                focusRequester = refreshFocus,
            )
            if (offersCode) {
                SheetRow(
                    icon = LoungeIcons.Refresh,
                    title = stringResource(R.string.plugins_new_code),
                    onClick = { refreshAsked = System.currentTimeMillis(); scope.launch(Dispatchers.IO) { core.newPluginCode(p.id) } },
                    // A row taken away loses focus too, which is not the person moving off it.
                    modifier = Modifier.onFocusChanged { if (it.hasFocus || stillOffersCode) codeRowFocused = it.hasFocus },
                )
            }
        }
        SignOut(offered = p.canSignOut, below = logFocus) { signOut(p.name) }
        SheetRow(
            icon = LoungeIcons.Info,
            title = stringResource(R.string.plugins_log),
            value = stringResource(if (showLog) DesignR.string.common_hide else DesignR.string.common_show),
            onClick = {
                showLog = !showLog
                if (showLog) scope.launch { log = withContext(Dispatchers.IO) { core.pluginLog(pluginId) } }
            },
            focusRequester = logFocus,
        )
        if (showLog) {
            Column(Modifier.padding(start = 20.dp, top = 4.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                val lines = log
                when {
                    lines == null -> Text(stringResource(R.string.plugins_loading), style = LoungeTheme.typography.caption, color = colors.dust)
                    lines.isEmpty() -> Text(stringResource(R.string.plugins_log_empty), style = LoungeTheme.typography.caption, color = colors.dust)
                    else -> lines.takeLast(12).forEach { line ->
                        Text(line.substringAfter(' '), style = LoungeTheme.typography.caption, color = colors.dust, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    }
                }
            }
        }
        if (!p.builtIn) {
            Spacer(Modifier.height(8.dp))
            Hairline(Modifier.fillMaxWidth())
            Spacer(Modifier.height(8.dp))
            // Removing forgets the plugin's servers and passwords too, so it asks once more first;
            // moving away takes the question back. It deletes files, so it runs off the main thread.
            var confirming by remember(p.id) { mutableStateOf(false) }
            SheetRow(
                icon = LoungeIcons.Trash,
                title = stringResource(if (confirming) R.string.plugins_remove_confirm else R.string.plugins_remove),
                titleColor = if (confirming) colors.ember else colors.limelight,
                accent = colors.ember,
                modifier = Modifier.onFocusChanged { if (!it.isFocused) confirming = false },
                onClick = {
                    if (!confirming) {
                        confirming = true
                    } else {
                        scope.launch {
                            withContext(Dispatchers.IO) { core.removePlugin(p.id) }
                            memory.plugins = memory.plugins?.filter { it.id != p.id }
                            say(resources.getString(R.string.plugins_removed, p.name))
                            onRemoved()
                        }
                    }
                },
            )
        }
    }
    // A plugin that passes on what is marked or hidden says so, between where it reaches and how often.
    val lines = listOfNotNull(
        reachText(p),
        if (p.told) stringResource(R.string.plugins_told) else null,
        refreshWords(p.refreshMinutes, p.refreshSeconds),
        stringResource(R.string.plugins_publisher_key, p.publisher.take(8).chunked(4).joinToString(" ")),
    )
    SheetFootnote(*lines.toTypedArray())
}

/** Items in a sentence: "a", "a and b", "a, b and c". */
@Composable
private fun joined(parts: List<String>): String {
    if (parts.size < 2) return parts.firstOrNull().orEmpty()
    val before = parts.dropLast(1).reduce { said, next -> stringResource(R.string.plugins_list_next, said, next) }
    return stringResource(R.string.plugins_list_last, before, parts.last())
}

/** Whether a plugin may connect to something at home: it finds devices there, or is given an address that may be one. */
fun PluginInfo.mayReachHome(): Boolean = fetchHosts.any { it == "local-network" || it.startsWith("$") }

/** Where a plugin may connect, as a sentence; a host it names is shown as it is. */
@Composable
private fun reachText(p: PluginInfo): String {
    val places = p.fetchHosts.mapNotNull { h ->
        when {
            h.startsWith("$") -> p.settings.firstOrNull { it.key == h.drop(1) }?.let { stringResource(R.string.plugins_reach_setting, it.label) }
            h == "*" -> stringResource(R.string.plugins_reach_anywhere)
            h == "local-network" -> stringResource(R.string.plugins_reach_home_network)
            h == "localhost" || h == "127.0.0.1" || h == "::1" -> stringResource(R.string.plugins_reach_this_tv)
            else -> h
        }
    }.distinct()
    if (places.isEmpty()) return stringResource(R.string.plugins_reach_nothing)
    return stringResource(if (p.selfSignedServers) R.string.plugins_reach_self_signed else R.string.plugins_reach, joined(places))
}

/**
 * What the plugin waits on the person for. A sign-in shows a QR code of its page when it has one,
 * where to go and the code to enter, large enough to read from the sofa, and says when the TV
 * goes on without a press; any other step is said in words.
 */
@Composable
private fun AskCard(ask: PluginAsk) {
    val colors = LoungeTheme.colors
    val link = ask.link
    if (link == null && ask.code == null) {
        Text(ask.say, style = LoungeTheme.typography.meta, color = colors.houselight)
        return
    }
    Row(horizontalArrangement = Arrangement.spacedBy(24.dp), verticalAlignment = Alignment.CenterVertically) {
        ask.qrPngPath?.let { path ->
            AsyncImage(model = path, contentDescription = null, modifier = Modifier.size(200.dp).clip(RoundedCornerShape(12.dp)))
        }
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(stringResource(if (link != null) R.string.plugins_ask_sign_in_phone else R.string.plugins_ask_sign_in), style = LoungeTheme.typography.title, color = colors.houselight)
            // With a page to open, the code follows it; without one, the plugin says where the code goes.
            val where = when {
                link == null -> ask.after
                ask.linkText != null -> stringResource(if (ask.code != null) R.string.plugins_ask_open_enter else R.string.plugins_ask_open, ask.linkText!!)
                else -> stringResource(if (ask.code != null) R.string.plugins_ask_tap_enter else R.string.plugins_ask_tap)
            }
            where?.let { Text(it, style = LoungeTheme.typography.meta, color = colors.dust) }
            ask.code?.let { Text(it, style = LoungeTheme.typography.displayL, color = colors.limelight, maxLines = 1) }
            if (link != null) ask.after?.let { Text(it, style = LoungeTheme.typography.caption, color = colors.dust) }
            if (ask.watched) Text(stringResource(R.string.plugins_ask_carries_on), style = LoungeTheme.typography.caption, color = colors.dust)
        }
    }
}

@Composable
private fun StatusLine(p: PluginInfo) {
    val colors = LoungeTheme.colors
    val (text, color) = when {
        p.enabled && p.lastError != null -> p.lastError!! to colors.ember
        // The plugin that reaches an AI model brings no items, so it says its server answered.
        p.enabled && p.lastRefreshMs != null && p.kinds.all { it == ASSISTANT_KIND } && p.items == 0u ->
            stringResource(R.string.plugins_assistant_answered, Words.ago(LocalResources.current, System.currentTimeMillis() - p.lastRefreshMs!!)) to colors.signal
        p.enabled && p.lastRefreshMs != null ->
            pluralStringResource(R.plurals.plugins_items_refreshed, p.items.toInt(), p.items.toInt(), Words.ago(LocalResources.current, System.currentTimeMillis() - p.lastRefreshMs!!)) to colors.signal
        p.enabled -> stringResource(R.string.plugins_fetching_first) to colors.dust
        !p.configured -> stringResource(R.string.plugins_fill_in_settings) to colors.houselight
        // Off and ready: the switch row below says so.
        else -> return
    }
    Text(text, style = LoungeTheme.typography.meta, color = color)
}

/** How long after the keyboard goes away a Back still belongs to the press that sent it away. */
private const val KEYBOARD_BACK_MS = 300L

/** About three lines of `caption` in the sheet, in Latin letters: help this long reads whole. */
private const val SHORT_HELP = 160

/** A setting's help as the TV shows it: whole when short, else its first sentence and a pointer to the phone. */
internal fun shortHelp(resources: Resources, text: String): String {
    val trimmed = text.trim()
    if (lineLength(trimmed) <= SHORT_HELP) return trimmed
    // Chinese sets no space after a sentence, and a quote or bracket may close after its stop.
    val end = Regex("""[.!?](?=\s+["“‘(«]?[\p{Lu}0-9])|[。！？]+[”’」』）]*(?=.)""", RegexOption.DOT_MATCHES_ALL).find(trimmed)?.range?.last ?: return trimmed
    return resources.getString(R.string.plugins_help_on_phone, trimmed.substring(0, end + 1))
}

/**
 * The option a choice setting shows after a step of [by] from the one whose value is [held], round
 * and round. A value it does not offer counts as its default.
 */
internal fun steppedOption(setting: PluginSettingInfo, held: String?, by: Int): PluginSettingOption? {
    val options = setting.options
    val at = options.indexOfFirst { it.value == held }.takeIf { it >= 0 } ?: options.indexOfFirst { it.value == setting.defaultValue }.coerceAtLeast(0)
    return options.getOrNull((at + by).mod(options.size.coerceAtLeast(1)))
}

/** How long a choice row shows what was chosen on it while the TV has yet to hold it. */
private const val CHOICE_HELD_MS = 6_000L

/** A number as people write one: digits with an optional sign, decimal point and exponent. */
private val PLAIN_NUMBER = Regex("""[+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?""")

/**
 * What a number setting keeps of what was [typed]: the number written plainly, the nearer bound
 * for one past it, and what it [held] before for words that are no number. A setting without
 * bounds keeps what was typed.
 */
internal fun keptNumber(setting: PluginSettingInfo, typed: String, held: String): String {
    val (min, max) = setting.min to setting.max
    if (setting.kind != "number" || (min == null && max == null) || typed.isBlank()) return typed
    val number = typed.trim().takeIf { PLAIN_NUMBER.matches(it) }?.toDoubleOrNull()?.takeIf { it.isFinite() } ?: return held
    val within = number.coerceIn(min ?: Double.NEGATIVE_INFINITY, max ?: Double.POSITIVE_INFINITY)
    return if (within == Math.floor(within) && Math.abs(within) < 1e15) within.toLong().toString() else within.toString()
}

/** Takes a saved password away. It asks once more first, and moving off the row takes the question back. */
@Composable
internal fun RemoveSaved(onRemove: () -> Unit) {
    val colors = LoungeTheme.colors
    var asking by remember { mutableStateOf(false) }
    SheetRow(
        icon = null,
        title = stringResource(if (asking) R.string.plugins_setting_remove_saved_yes else R.string.plugins_setting_remove_saved),
        titleColor = if (asking) colors.ember else colors.limelight,
        height = 56.dp,
        onClick = {
            if (asking) onRemove()
            asking = !asking
        },
        modifier = Modifier.onFocusChanged { if (!it.hasFocus) asking = false },
    )
}

/**
 * Forgets the sign-in a plugin keeps on this TV, while one is [offered]. It asks once more first,
 * saying what stays; moving off the row takes the question back, and presses while [signOut]
 * runs do nothing. When the row goes, focus that was on it moves to the row [below].
 */
@Composable
internal fun SignOut(offered: Boolean, below: FocusRequester, signOut: suspend () -> Unit) {
    val colors = LoungeTheme.colors
    val scope = rememberCoroutineScope()
    var asking by remember { mutableStateOf(false) }
    var working by remember { mutableStateOf(false) }
    var focused by remember { mutableStateOf(false) }
    val stillOffered by rememberUpdatedState(offered)
    LaunchedEffect(offered) {
        if (offered) return@LaunchedEffect
        asking = false
        if (focused) {
            focused = false
            below.requestWhenReady()
        }
    }
    if (!offered) return
    SheetRow(
        icon = LoungeIcons.Lock,
        title = stringResource(if (asking) R.string.plugins_sign_out_confirm else R.string.plugins_sign_out),
        titleColor = if (asking) colors.ember else colors.limelight,
        subtitle = if (asking) stringResource(R.string.plugins_sign_out_keeps) else null,
        subtitleLines = WHOLE,
        onClick = {
            when {
                working -> Unit
                !asking -> asking = true
                else -> {
                    asking = false
                    working = true
                    scope.launch {
                        try {
                            signOut()
                        } finally {
                            working = false
                        }
                    }
                }
            }
        },
        // A row taken away loses focus too, which is not the person moving off it.
        modifier = Modifier.onFocusChanged {
            if (it.hasFocus || stillOffered) focused = it.hasFocus
            if (!it.hasFocus) asking = false
        },
    )
}

/**
 * A plugin setting as a row: a field with its label above, a toggle as a switch row, or a choice
 * as a row that steps through its options. OK opens the keyboard on a field, and Done, Back or
 * leaving saves what was typed, as does text typed on the phone into the focused field. [hint]
 * stands in an empty field in place of the setting's own words.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun SettingField(
    setting: PluginSettingInfo,
    focusRequester: FocusRequester,
    alsoFocus: FocusRequester?,
    onCommit: (String?) -> Unit,
    onToggle: (Boolean) -> Unit,
    hint: String? = null,
    /** Goes up each time a save of this setting fails. */
    unkept: Int = 0,
) {
    val colors = LoungeTheme.colors
    val visuals = LoungeTheme.visuals
    val also = if (alsoFocus != null) Modifier.focusRequester(alsoFocus) else Modifier
    val resources = LocalResources.current
    val label = if (setting.required) setting.label else stringResource(R.string.plugins_setting_optional, setting.label)
    if (setting.kind == "toggle") {
        val held = (setting.value ?: setting.defaultValue) == "true"
        // What was just pressed, shown until the TV's own list of settings holds it too, so a
        // second press made in that time turns the switch back and not round again.
        var pressed by remember(setting.key) { mutableStateOf<Boolean?>(null) }
        LaunchedEffect(held, pressed) {
            if (pressed != null && pressed != held) delay(CHOICE_HELD_MS)
            pressed = null
        }
        // A press the TV could not keep is not shown as made.
        LaunchedEffect(unkept) { if (unkept > 0) pressed = null }
        val on = pressed ?: held
        SheetRow(
            icon = null,
            title = setting.label,
            subtitle = setting.help?.let { shortHelp(resources, it) },
            subtitleLines = WHOLE,
            value = stringResource(if (on) DesignR.string.common_on else DesignR.string.common_off),
            accent = if (on) colors.signal else colors.dust,
            onClick = {
                pressed = !on
                onToggle(!on)
            },
            focusRequester = focusRequester,
            modifier = also,
        )
        return
    }
    if (setting.kind == "choice") {
        val held = setting.value ?: setting.defaultValue
        // What was just chosen here, shown until the TV's own list of settings holds it too. One the
        // TV never comes to hold is let go, and the row shows what the TV holds again.
        var chosen by remember(setting.key) { mutableStateOf<String?>(null) }
        LaunchedEffect(held, chosen) {
            if (chosen != null && chosen != held) delay(CHOICE_HELD_MS)
            chosen = null
        }
        // OK and Right show the next option and Left the one before, and each is saved as it is shown.
        val step = { by: Int ->
            steppedOption(setting, chosen ?: held, by)?.let {
                chosen = it.value
                onCommit(it.value)
            } ?: Unit
        }
        SheetRow(
            icon = null,
            title = setting.label,
            subtitle = setting.help?.let { shortHelp(resources, it) },
            subtitleLines = WHOLE,
            value = steppedOption(setting, chosen ?: held, 0)?.label,
            onClick = { step(1) },
            onCycle = step,
            focusRequester = focusRequester,
            modifier = also,
        )
        return
    }
    // A secret is never shown back; a password is also masked while it is typed.
    val secret = setting.kind == "password" || setting.kind == "secret_url"
    val masked = setting.kind == "password"
    // A list pasted from the phone has an entry a line; the TV's one line shows them side by side.
    val onOneLine = remember { VisualTransformation { text -> TransformedText(AnnotatedString(text.text.replace('\n', ' ')), OffsetMapping.Identity) } }
    var field by remember(setting.key) { mutableStateOf(TextFieldValue(setting.value ?: "")) }
    var committed by remember(setting.key) { mutableStateOf(setting.value ?: "") }
    // What was typed is not held after a save that failed, so typing it again saves it again.
    LaunchedEffect(unkept) { if (unkept > 0) committed = setting.value ?: "" }
    var rowFocused by remember { mutableStateOf(false) }
    var editing by remember { mutableStateOf(false) }
    // A secret taken away leaves nothing typed either, so the field says that none is set.
    LaunchedEffect(setting.hasValue) {
        if (!setting.hasValue && setting.value == null && committed.isNotEmpty() && !editing) {
            field = TextFieldValue("")
            committed = ""
        }
    }
    // Only a press that began on the row opens the keyboard, not the release of the one that opened the page.
    var pressed by remember { mutableStateOf(false) }
    val focused = rowFocused || editing
    val keyboard = LocalSoftwareKeyboardController.current
    val editor = remember { FocusRequester() }
    val scope = rememberCoroutineScope()
    // Read when an edit ends, which may be a later composition than the one it began in.
    val rowFocus = rememberUpdatedState(focusRequester)
    val save = rememberUpdatedState(onCommit)
    PhoneTextInput(active = focused) { typed ->
        val next = field.text + typed
        field = TextFieldValue(next, TextRange(next.length))
    }
    fun commit() {
        val text = keptNumber(setting, field.text, committed)
        // A secret's field starts empty whatever is saved, so left blank it keeps what is saved.
        if (secret && text.isBlank() && committed.isBlank()) {
            field = TextFieldValue("")
            return
        }
        if (text != field.text) {
            field = TextFieldValue(text, TextRange(text.length))
        }
        if (text != committed) {
            committed = text
            save.value(text.ifBlank { null })
        }
    }
    fun stopEditing() {
        commit()
        editing = false
        keyboard?.hide()
        // The row may be on its way out with its sheet, and then has no focus to take.
        runCatching { rowFocus.value.requestFocus() }
    }
    // Back with the keyboard up goes to the keyboard, which only puts itself away. Its going away
    // ends the edit, so that one press also returns to the row.
    val keyboardUp = rememberUpdatedState(WindowInsets.isImeVisible)
    var keyboardLeft by remember { mutableStateOf(false) }
    LaunchedEffect(editing) {
        if (!editing) return@LaunchedEffect
        // Only a keyboard seen to come up for this edit is seen to leave it; otherwise Back works as below.
        snapshotFlow { keyboardUp.value }.first { !it }
        snapshotFlow { keyboardUp.value }.first { it }
        snapshotFlow { keyboardUp.value }.first { !it }
        keyboardLeft = true
        stopEditing()
    }
    LaunchedEffect(keyboardLeft) {
        if (keyboardLeft) {
            delay(KEYBOARD_BACK_MS)
            keyboardLeft = false
        }
    }
    // While the field is open with the keyboard already away, Back returns to the row rather than
    // closing the sheet. The press that put the keyboard away is not passed on to the sheet either.
    val sheetBack = LocalSheetBack.current
    DisposableEffect(editing, keyboardLeft) {
        val handler = { if (editing) stopEditing(); true }
        if (editing || keyboardLeft) sheetBack.handler = handler
        onDispose { if (sheetBack.handler === handler) sheetBack.handler = null }
    }
    val placeholder = when {
        hint != null -> hint
        secret && setting.hasValue -> stringResource(R.string.plugins_setting_secret_saved)
        setting.defaultValue != null -> setting.defaultValue!!
        else -> stringResource(R.string.plugins_setting_not_set)
    }
    // What TalkBack says after the label while the field is empty.
    val state = when {
        field.text.isNotEmpty() -> null
        hint != null -> hint
        secret && setting.hasValue -> stringResource(R.string.plugins_setting_saved)
        setting.defaultValue != null -> stringResource(R.string.plugins_setting_not_set_uses, setting.defaultValue!!)
        else -> stringResource(R.string.plugins_setting_not_set)
    }
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(label, style = LoungeTheme.typography.caption, color = colors.dust)
        Box(
            Modifier
                .fillMaxWidth()
                .height(56.dp)
                .lightGlow(colors.houselight, if (focused) visuals.glowAlpha * 0.8f else 0f, cornerRadius = 12.dp)
                .clip(RoundedCornerShape(12.dp))
                .background(if (focused) colors.curtainEdge else colors.velvet)
                .focusRim(colors, { if (focused) 1f else 0f }, 12.dp)
                .focusRequester(focusRequester)
                .then(also)
                .onFocusChanged {
                    if (rowFocused && !it.isFocused && !editing) commit()
                    rowFocused = it.isFocused
                }
                .onPreviewKeyEvent { e ->
                    val ok = e.key == Key.DirectionCenter || e.key == Key.Enter || e.key == Key.NumPadEnter
                    if (editing || !ok) return@onPreviewKeyEvent false
                    when (e.type) {
                        KeyEventType.KeyDown -> pressed = true
                        KeyEventType.KeyUp -> if (pressed) {
                            pressed = false
                            editing = true
                            scope.launch { if (editor.requestWhenReady()) keyboard?.show() }
                        }
                    }
                    true
                }
                .focusable()
                .semantics {
                    contentDescription = label
                    state?.let { stateDescription = it }
                }
                .padding(horizontal = 16.dp),
            contentAlignment = Alignment.CenterStart,
        ) {
            if (field.text.isEmpty()) Text(placeholder, style = LoungeTheme.typography.title, color = colors.dust, maxLines = 1, overflow = TextOverflow.Ellipsis)
            BasicTextField(
                value = field,
                onValueChange = { field = it },
                singleLine = true,
                textStyle = LoungeTheme.typography.title.copy(color = colors.limelight),
                cursorBrush = SolidColor(colors.houselight),
                visualTransformation = when {
                    masked -> PasswordVisualTransformation()
                    setting.kind == "list" -> onOneLine
                    else -> VisualTransformation.None
                },
                keyboardOptions = KeyboardOptions(
                    imeAction = ImeAction.Done,
                    keyboardType = when (setting.kind) {
                        "url", "secret_url" -> KeyboardType.Uri
                        "number" -> KeyboardType.Number
                        "password" -> KeyboardType.Password
                        else -> KeyboardType.Text
                    },
                    showKeyboardOnFocus = false,
                ),
                keyboardActions = KeyboardActions(onDone = { stopEditing() }),
                modifier = Modifier
                    .fillMaxWidth()
                    .focusRequester(editor)
                    // Reached only through OK on the row, so walking down a page never raises the keyboard.
                    .focusProperties { canFocus = editing }
                    // The field would drop focus on Back's press; the sheet's release then returns to the row.
                    .onPreviewKeyEvent { e -> editing && e.key == Key.Back && e.type == KeyEventType.KeyDown }
                    .onFocusChanged {
                        if (editing && !it.isFocused) {
                            commit()
                            editing = false
                        }
                    }
                    .semantics { contentDescription = label },
            )
        }
        setting.help?.let { Text(shortHelp(resources, it), style = LoungeTheme.typography.caption, color = colors.dust) }
    }
}

/** How often a plugin refreshes: by the second for one that follows things at home, else by the minute. */
@Composable
internal fun refreshWords(minutes: UInt, seconds: UInt): String =
    if (seconds > 0u) {
        pluralStringResource(R.plurals.plugins_refreshes_seconds, seconds.toInt(), seconds.toInt())
    } else {
        pluralStringResource(R.plurals.plugins_refreshes_minutes, minutes.toInt(), minutes.toInt())
    }
