package tv.lounge.feature.home.phone

import android.content.res.Resources
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Text
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import tv.lounge.core.CompanionStatus
import tv.lounge.core.CoreClient
import tv.lounge.core.PairingInfo
import tv.lounge.core.reason
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.design.R as DesignR
import tv.lounge.feature.home.R
import tv.lounge.feature.home.WhileStarted
import tv.lounge.feature.home.readsAsSentence
import tv.lounge.feature.home.sheets.SheetFootnote
import tv.lounge.feature.home.sheets.SheetHeading
import tv.lounge.feature.home.settings.HomeNetworkRow
import tv.lounge.feature.home.sheets.SheetRow
import tv.lounge.feature.home.sheets.WHOLE

/**
 * The phone companion: a web app the TV serves on the home network. Pair by scanning the QR
 * code or typing the six digits; both expire after five minutes, and a new code takes their
 * place as soon as a phone pairs.
 */
@Composable
fun CompanionSheet(core: CoreClient, enabled: Boolean, onSetEnabled: (Boolean) -> Unit, say: (String) -> Unit, onPowerSetup: () -> Unit, firstFocus: FocusRequester) {
    val colors = LoungeTheme.colors
    val resources = LocalResources.current
    val scope = rememberCoroutineScope()
    var status by remember { mutableStateOf<CompanionStatus?>(null) }
    var pairing by remember { mutableStateOf<PairingInfo?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var forgetFailed by remember { mutableStateOf(false) }
    var forgetting by remember { mutableStateOf(false) }
    var forgotten by remember { mutableStateOf(false) }
    // Starting binds a port and a new code writes its picture, so the server's calls run off the main thread.
    suspend fun newCode() {
        withContext(Dispatchers.IO) { core.companionPairing() }.onSuccess { pairing = it; error = null }.onFailure { pairing = null; error = pairingProblem(resources, it) }
    }
    suspend fun refresh() {
        val s = withContext(Dispatchers.IO) { core.companionStatus() }
        status = s
        if (!s.running) return
        // The core replaces a used code at once, so a new one is asked for only when it offers none.
        val live = s.livePairing()
        if (live != null) { pairing = live; error = null } else newCode()
    }
    LaunchedEffect(enabled) {
        if (enabled) {
            withContext(Dispatchers.IO) { if (core.companionStatus().running) null else core.startCompanion(CoreClient.COMPANION_PORT) }
                ?.onFailure { error = companionStartProblem(resources, it) }
        } else {
            withContext(Dispatchers.IO) { core.stopCompanion() }
            pairing = null
        }
        refresh()
    }
    WhileStarted {
        while (true) {
            kotlinx.coroutines.delay(2000)
            refresh()
        }
    }

    SheetHeading(stringResource(DesignR.string.common_phone_companion), stringResource(R.string.sheets_companion_subtitle))
    val running = enabled && status?.running == true
    SheetRow(
        icon = LoungeIcons.Phone,
        title = stringResource(DesignR.string.common_phone_companion),
        subtitle = if (enabled) null else stringResource(R.string.sheets_companion_turn_on),
        value = stringResource(if (enabled) DesignR.string.common_on else DesignR.string.common_off),
        accent = if (running) colors.signal else colors.dust,
        onClick = { onSetEnabled(!enabled) },
        focusRequester = firstFocus,
    )
    HomeNetworkRow(needs = enabled, core, say, onPowerSetup)
    Spacer(Modifier.height(20.dp))
    val s = status
    if (enabled) {
        val p = pairing
        val why = error
        if (why != null) {
            Text(why, style = LoungeTheme.typography.meta, color = colors.ember)
        } else if (s != null && s.running && p != null) {
            Column(horizontalAlignment = Alignment.CenterHorizontally, modifier = Modifier.fillMaxWidth()) {
                Box(Modifier.size(300.dp).clip(RoundedCornerShape(16.dp)).background(colors.limelight)) {
                    coil3.compose.AsyncImage(model = p.qrPngPath, contentDescription = stringResource(R.string.sheets_companion_code_description), modifier = Modifier.fillMaxSize())
                }
                Spacer(Modifier.height(20.dp))
                Text(stringResource(R.string.sheets_companion_or_type), style = LoungeTheme.typography.meta, color = colors.dust)
                Spacer(Modifier.height(6.dp))
                Text(p.code.chunked(3).joinToString(" "), style = LoungeTheme.typography.displayL, color = colors.limelight)
                Spacer(Modifier.height(10.dp))
                Text(s.url?.let { stringResource(R.string.sheets_companion_at, it) } ?: "", style = LoungeTheme.typography.caption, color = colors.dust)
            }
            Spacer(Modifier.height(20.dp))
            SheetRow(
                icon = LoungeIcons.Refresh,
                title = stringResource(R.string.sheets_companion_new_code),
                onClick = { scope.launch { newCode() } },
            )
        } else {
            Text(stringResource(R.string.sheets_companion_starting), style = LoungeTheme.typography.meta, color = colors.dust)
        }
        if (s != null) {
            Spacer(Modifier.height(8.dp))
            // Forgetting asks once more first, and moving away takes the question back. One that
            // could not be saved would undo itself at the next restart, so it stays on offer.
            SheetRow(
                icon = LoungeIcons.Phone,
                title = stringResource(if (forgetting) R.string.sheets_companion_forget_confirm else R.string.sheets_companion_paired),
                titleColor = if (forgetting) colors.ember else colors.limelight,
                subtitle = when {
                    forgetFailed -> stringResource(R.string.sheets_companion_forget_failed)
                    forgetting -> stringResource(R.string.sheets_companion_forget_warning)
                    forgotten && s.paired == 0u -> stringResource(R.string.sheets_companion_forgotten)
                    s.paired > 0u -> stringResource(R.string.sheets_companion_forget_hint)
                    else -> null
                },
                subtitleLines = WHOLE,
                value = if (forgetting) null else if (s.paired == 0u) stringResource(R.string.sheets_companion_paired_none) else s.paired.toString(),
                accent = if (forgetFailed) colors.ember else colors.dust,
                modifier = Modifier.onFocusChanged { if (!it.isFocused) forgetting = false },
                onClick = {
                    when {
                        forgetting -> {
                            forgetting = false
                            scope.launch {
                                forgetFailed = withContext(Dispatchers.IO) { core.companionForgetAll() }.isFailure
                                forgotten = !forgetFailed
                                refresh()
                            }
                        }
                        s.paired > 0u || forgetFailed -> forgetting = true
                    }
                },
            )
        }
    }
    SheetFootnote(
        stringResource(R.string.sheets_companion_footnote_network),
        stringResource(R.string.sheets_companion_footnote_home_screen),
    )
}

/** The live code when it was made for the TV's present address, or null when a new one has to be made. */
internal fun CompanionStatus.livePairing(): PairingInfo? = pairing?.takeIf { p -> url?.let { p.url.startsWith(it) } == true }

/** Why the companion could not start, with what to do; the raw reason goes to the log. */
internal fun companionStartProblem(resources: Resources, e: Throwable): String {
    val why = e.reason
    android.util.Log.w("Lounge", "companion: $why")
    return when {
        "in use" in why -> resources.getString(R.string.sheets_companion_port_in_use, CoreClient.COMPANION_PORT.toString())
        else -> resources.getString(R.string.sheets_companion_cant_start)
    }
}

/** Why no pairing code could be made: the core's own sentence when it wrote one, with the raw reason in the log. */
internal fun pairingProblem(resources: Resources, e: Throwable): String {
    val why = e.reason
    android.util.Log.w("Lounge", "companion: $why")
    return if (readsAsSentence(why)) why.trim() else resources.getString(R.string.sheets_companion_no_code)
}
