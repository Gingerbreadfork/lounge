package tv.lounge.feature.home.ask

import android.content.Context
import android.os.Bundle
import android.speech.tts.TextToSpeech
import android.speech.tts.UtteranceProgressListener
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Icon
import androidx.tv.material3.Text
import kotlin.coroutines.resume
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withTimeoutOrNull
import tv.lounge.core.LayoutCommand
import tv.lounge.core.RowSize
import tv.lounge.core.TileKind
import tv.lounge.design.ButtonKind
import tv.lounge.design.Dimens
import tv.lounge.design.Lights
import tv.lounge.design.LoungeButton
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.design.R as DesignR
import tv.lounge.design.focusRim
import tv.lounge.design.lightGlow
import java.util.Locale
import tv.lounge.feature.home.R
import tv.lounge.feature.home.TileView
import tv.lounge.feature.home.about.shown
import tv.lounge.feature.home.inChinese
import tv.lounge.feature.home.lineLength
import tv.lounge.feature.home.quotedNames
import tv.lounge.feature.home.requestWhenReady
import tv.lounge.feature.home.screensaver.words
import tv.lounge.feature.home.search.Hearing
import tv.lounge.feature.home.search.HearingContent
import tv.lounge.feature.home.search.MicLamp
import tv.lounge.feature.home.search.PanelCard
import tv.lounge.feature.home.search.heard
import tv.lounge.feature.home.search.listensHere
import tv.lounge.feature.home.search.rememberListener
import tv.lounge.feature.home.tilePress
import tv.lounge.feature.home.tileSize
import tv.lounge.feature.home.tv.SET_OFF
import tv.lounge.feature.home.tv.label

/** The widest the tiles of one answer may be together, so the card stays inside the screen. */
private val ANSWER_WIDTH = 1320.dp

/** Where a question stands once it has been heard. */
private sealed interface AskTurn {
    val said: String

    data class Thinking(override val said: String, val step: AskStep) : AskTurn
    data class Answered(override val said: String, val answer: AskAnswer, val spoken: Boolean) : AskTurn
    /** [doing] once the person has said yes and it is being done, when no further press counts. */
    data class Confirming(override val said: String, val deed: AskDeed, val doing: Boolean = false, val more: Boolean = false) : AskTurn
    /** No answer came, or with [undone] something the person said yes to could not be done. */
    data class Failed(override val said: String, val why: String?, val undone: Boolean = false) : AskTurn
}

/**
 * Reads answers out through the TV's speech engine, where it has one. The engine takes a moment
 * to start, so what is said before it is ready waits for it.
 */
@Stable
internal class AskVoice(private val context: Context) {
    private var engine: TextToSpeech? = null
    private var ready = false
    private var waiting: Pair<String, Locale>? = null

    /** Whether an answer is being read out now. */
    var speaking by mutableStateOf(false)
        private set

    /** Starts the engine ahead of the first answer, and has it load its voice for [locale]. */
    fun warm(locale: Locale) {
        if (engine != null) return
        engine = runCatching {
            TextToSpeech(context.applicationContext) { status ->
                ready = status == TextToSpeech.SUCCESS
                if (!ready) android.util.Log.w("Lounge", "ask: the TV's speech engine did not start ($status)")
                val first = waiting
                waiting = null
                if (ready) first?.let { (text, wanted) -> speak(text, wanted) } ?: runCatching { engine?.setLanguage(locale) }
            }
        }.getOrNull()
        engine?.setOnUtteranceProgressListener(object : UtteranceProgressListener() {
            override fun onStart(utteranceId: String?) { speaking = true }
            override fun onDone(utteranceId: String?) { speaking = false }
            @Deprecated("Deprecated in Java")
            override fun onError(utteranceId: String?) { speaking = false }
            override fun onStop(utteranceId: String?, interrupted: Boolean) { speaking = false }
        })
    }

    fun say(text: String, locale: Locale) {
        warm(locale)
        if (ready) speak(text, locale) else waiting = text to locale
    }

    private fun speak(text: String, locale: Locale) {
        val tts = engine ?: return
        val fits = runCatching { tts.setLanguage(locale) }.getOrDefault(TextToSpeech.LANG_NOT_SUPPORTED)
        if (fits == TextToSpeech.LANG_MISSING_DATA || fits == TextToSpeech.LANG_NOT_SUPPORTED) {
            android.util.Log.w("Lounge", "ask: the TV's speech engine has no voice for ${locale.toLanguageTag()}")
            return
        }
        runCatching { tts.speak(text, TextToSpeech.QUEUE_FLUSH, Bundle(), "ask") }
    }

    /** Stops what is being read, and what was about to be. */
    fun stop() {
        waiting = null
        runCatching { engine?.stop() }
        speaking = false
    }

    fun release() {
        stop()
        runCatching { engine?.shutdown() }
        engine = null
        ready = false
    }
}

/** How long the TV's speech engine is given to say what it has. */
private const val VOICE_ANSWERS_MS = 5_000L

/**
 * Whether the TV's speech engine has a voice for [locale], which is what [AskVoice] needs to read
 * an answer out. False where the TV has no engine, and null where it did not say in time.
 */
internal suspend fun hasVoice(context: Context, locale: Locale): Boolean? = withTimeoutOrNull(VOICE_ANSWERS_MS) {
    suspendCancellableCoroutine { answer ->
        var engine: TextToSpeech? = null
        engine = runCatching {
            TextToSpeech(context.applicationContext) { status ->
                val fits = if (status == TextToSpeech.SUCCESS) runCatching { engine?.isLanguageAvailable(locale) }.getOrNull() else TextToSpeech.LANG_NOT_SUPPORTED
                runCatching { engine?.shutdown() }
                if (answer.isActive) answer.resume(fits?.let { it != TextToSpeech.LANG_MISSING_DATA && it != TextToSpeech.LANG_NOT_SUPPORTED })
            }
        }.getOrNull()
        if (engine == null && answer.isActive) answer.resume(false)
        answer.invokeOnCancellation { runCatching { engine?.shutdown() } }
    }
}

/**
 * Ask AI's panel. It starts as the listening panel does, and what is heard goes to the AI model
 * instead of to search: the card says what it is waiting on, then grows into the answer. An
 * answer is a sentence, or a few things from this TV to open, and something done ends the panel
 * with a word in the corner.
 *
 * [heard] is a question already taken elsewhere, which is asked at once: by the TV's own
 * listening screen, or typed, in which case [heardSpoken] is false and its answer is not read out.
 * Switching something, the sleep timer and the TV's controls are asked about before they are done.
 * [examples] are questions to try, shown while nothing has been said. [quiet] says whether
 * nothing is playing, so an answer may be read out when [aloud].
 */
@Composable
internal fun AskPanel(
    language: String?,
    visibleState: MutableTransitionState<Boolean>,
    session: AskSession,
    heard: String?,
    heardSpoken: Boolean,
    listensHere: Boolean,
    examples: List<String>,
    aloud: Boolean,
    quiet: () -> Boolean,
    onTvScreen: (() -> Unit)?,
    onAsked: () -> Unit,
    onOpen: (List<AskThing>) -> Unit,
    onPressed: (AskThing) -> Unit,
    onDid: (String, LayoutCommand?) -> Unit,
    /** The words the model has written so far, while it is still writing. */
    saying: () -> String = { "" },
    /** Each answer as it is given, with the question it answers. */
    onAnswered: (String, AskAnswer) -> Unit = { _, _ -> },
    /** A question the panel let go of before its answer came. */
    onGivenUp: (String) -> Unit = {},
    onSearch: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    val context = LocalContext.current
    val colors = LoungeTheme.colors
    val scope = rememberCoroutineScope()
    val firstFocus = remember { FocusRequester() }
    val againFocus = remember { FocusRequester() }
    var turn by remember { mutableStateOf<AskTurn?>(null) }
    var job by remember { mutableStateOf<Job?>(null) }
    val voice = remember { AskVoice(context) }
    DisposableEffect(voice) { onDispose { voice.release() } }
    val locale = remember(language) { language?.let(Locale::forLanguageTag) ?: context.resources.configuration.locales[0] }
    LaunchedEffect(aloud) { if (aloud) voice.warm(locale) }
    val opened = rememberUpdatedState(onOpen)
    val did = rememberUpdatedState(onDid)
    val answered = rememberUpdatedState(onAnswered)
    val givenUp = rememberUpdatedState(onGivenUp)
    // A panel that goes while a question waits tells so, since a phone may be waiting on it.
    DisposableEffect(Unit) { onDispose { (turn as? AskTurn.Thinking)?.let { givenUp.value(it.said) } } }

    fun ask(said: String, spoken: Boolean) {
        voice.stop()
        job?.cancel()
        turn = AskTurn.Thinking(said, AskStep.Thinking)
        onAsked()
        job = scope.launch {
            val answer = session.ask(said) { step -> turn = AskTurn.Thinking(said, step) }
            answered.value(said, answer)
            when (answer) {
                is AskAnswer.Open -> opened.value(answer.things)
                is AskAnswer.Did -> did.value(answer.words, answer.undo)
                is AskAnswer.Failed -> turn = AskTurn.Failed(said, answer.why)
                is AskAnswer.Confirm -> turn = AskTurn.Confirming(said, answer.deed, more = answer.more)
                is AskAnswer.Told, is AskAnswer.Here -> {
                    turn = AskTurn.Answered(said, answer, spoken)
                    val words = if (answer is AskAnswer.Told) answer.words else (answer as AskAnswer.Here).words
                    if (aloud && spoken && quiet() && words.isNotBlank()) voice.say(words, locale)
                }
            }
        }
    }

    /** Does what the person has just said yes to, once however often yes is pressed. */
    fun carryOut(asked: AskTurn.Confirming) {
        // Read afresh: a second press can come before the panel is drawn again.
        if ((turn as? AskTurn.Confirming)?.doing != false) return
        turn = asked.copy(doing = true)
        job = scope.launch {
            when (val done = session.carryOut(asked.deed)) {
                is AskAnswer.Open -> opened.value(done.things)
                is AskAnswer.Did -> did.value(done.words, done.undo)
                else -> turn = AskTurn.Failed(asked.said, (done as? AskAnswer.Failed)?.why, undone = true)
            }
        }
    }

    /** Whether something the person said yes to is under way, which Back and Cancel then leave be. */
    fun doing() = (turn as? AskTurn.Confirming)?.doing == true

    /** Closes the panel and lets go of a question still waiting. What the person said yes to is seen through. */
    fun leave() {
        if (doing()) return
        voice.stop()
        job?.cancel()
        onDismiss()
    }

    val leaving = !visibleState.targetState
    // Until a question the TV's own screen took has been asked, the panel does not listen for another.
    var waitsOnHeard by remember { mutableStateOf(heard != null) }
    val listener = rememberListener(
        language,
        leaving = leaving,
        onHeard = { words -> ask(words, spoken = true) },
        onTvScreen = onTvScreen,
        onDismiss = ::leave,
        listening = turn == null && !waitsOnHeard && listensHere,
    )
    // What the TV's own screen heard is asked as the panel opens.
    LaunchedEffect(Unit) {
        waitsOnHeard = false
        heard?.let { ask(it, spoken = heardSpoken) }
    }

    fun askAgain() {
        voice.stop()
        job?.cancel()
        // The panel listens again where it can. Without the microphone the TV's own screen does,
        // and on a TV that hears nothing the next question is typed in Search.
        if (listensHere && (listener.allowed || onTvScreen == null)) {
            turn = null
            listener.again()
        } else {
            onTvScreen?.invoke() ?: onSearch("")
        }
    }

    val now = turn
    val here = (now as? AskTurn.Answered)?.answer as? AskAnswer.Here
    // The tiles step down a size when a full row of them would not fit.
    val tileSizes = remember(here) { here?.things?.let(::answerSizes).orEmpty() }
    var focusedThing by remember(here) { mutableIntStateOf(0) }
    val light = here?.things?.getOrNull(focusedThing)?.let { colors.light(it.tile.lightArgb) } ?: colors.houselight
    val width = if (here != null) (tileSizes.fold(0.dp) { sum, s -> sum + s.width } + Dimens.gutter * (tileSizes.size - 1) + 96.dp).coerceAtLeast(720.dp) else 720.dp

    PanelCard(
        visibleState,
        pane = stringResource(R.string.ask_title),
        onDismiss = ::leave,
        width = width,
        light = light,
        centered = now == null || now is AskTurn.Thinking,
        onKey = { voice.stop() },
    ) {
        when (now) {
            null -> HearingContent(
                listener,
                hint = stringResource(R.string.ask_hint),
                askBody = stringResource(R.string.ask_microphone_body),
                firstFocus = firstFocus,
                onTvScreen = onTvScreen,
                onDismiss = onDismiss,
            ) {
                // They stay when nothing was heard, where one of them is the easy way on.
                val idle = listener.words.isEmpty() && listener.phase != Hearing.Asking && listener.phase != Hearing.Failed
                if (idle && examples.isNotEmpty()) {
                    Spacer(Modifier.height(28.dp))
                    Column(Modifier.fillMaxWidth().focusGroup(), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text(stringResource(R.string.ask_examples), style = LoungeTheme.typography.caption, color = colors.dust, modifier = Modifier.padding(start = 20.dp, bottom = 6.dp))
                        examples.forEach { example -> AskLine(example) { ask(example, spoken = false) } }
                    }
                }
            }
            is AskTurn.Thinking -> {
                MicLamp(lit = false, level = { 0f }, waiting = true)
                Spacer(Modifier.height(24.dp))
                val written = saying()
                if (written.isNotBlank()) {
                    // The answer as far as it has been written. It is read out once it is whole, not as it grows.
                    Text(now.said, style = LoungeTheme.typography.meta, color = colors.dust, textAlign = TextAlign.Center, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    Spacer(Modifier.height(10.dp))
                    Text(
                        written,
                        style = if (lineLength(written) <= 90) LoungeTheme.typography.displayL else LoungeTheme.typography.headline,
                        color = colors.limelight,
                        textAlign = TextAlign.Center,
                        modifier = Modifier.widthIn(max = ANSWER_WIDTH),
                    )
                } else {
                    val looking = now.step as? AskStep.Looking
                    Text(
                        when {
                            looking?.what != null -> stringResource(R.string.ask_looking_for, looking.what)
                            looking != null -> stringResource(R.string.ask_looking)
                            else -> stringResource(R.string.ask_thinking)
                        },
                        style = LoungeTheme.typography.headline,
                        color = colors.limelight,
                        textAlign = TextAlign.Center,
                        modifier = Modifier.semantics { heading(); liveRegion = LiveRegionMode.Polite },
                    )
                    Spacer(Modifier.height(10.dp))
                    Text(now.said, style = LoungeTheme.typography.title, color = colors.limelight, textAlign = TextAlign.Center, maxLines = 4, overflow = TextOverflow.Ellipsis)
                }
                Spacer(Modifier.height(32.dp))
                LoungeButton(stringResource(DesignR.string.common_cancel), onClick = ::leave, kind = ButtonKind.Secondary, focusRequester = firstFocus)
                LaunchedEffect(Unit) { firstFocus.requestWhenReady() }
            }
            is AskTurn.Answered -> {
                Said(now.said, marked = true)
                val answer = now.answer
                if (answer is AskAnswer.Here) {
                    if (answer.words.isNotBlank()) {
                        Spacer(Modifier.height(14.dp))
                        Text(answer.words, style = LoungeTheme.typography.headline, color = colors.limelight, maxLines = 3, overflow = TextOverflow.Ellipsis, modifier = Modifier.semantics { heading(); liveRegion = LiveRegionMode.Polite })
                    }
                    Spacer(Modifier.height(28.dp))
                    AnswerTiles(answer.things, tileSizes, firstFocus, below = againFocus, onFocused = { focusedThing = it }, onOpen = { thing -> voice.stop(); onPressed(thing) })
                    Reading(voice.speaking)
                    Spacer(Modifier.height(28.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                        LoungeButton(stringResource(R.string.ask_again), onClick = { askAgain() }, kind = ButtonKind.Secondary, icon = LoungeIcons.Mic, focusRequester = againFocus)
                        answer.more.forEach { next -> LoungeButton(next, onClick = { ask(next, spoken = false) }, kind = ButtonKind.Secondary) }
                    }
                } else if (answer is AskAnswer.Told) {
                    Spacer(Modifier.height(16.dp))
                    Text(
                        answer.words,
                        style = if (lineLength(answer.words) <= 90) LoungeTheme.typography.displayL else LoungeTheme.typography.headline,
                        color = colors.limelight,
                        maxLines = 7,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.semantics { heading(); liveRegion = LiveRegionMode.Polite },
                    )
                    Reading(voice.speaking)
                    Spacer(Modifier.height(24.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                        LoungeButton(stringResource(R.string.ask_again), onClick = { askAgain() }, icon = LoungeIcons.Mic, focusRequester = firstFocus)
                        LoungeButton(stringResource(R.string.ask_close), onClick = onDismiss, kind = ButtonKind.Secondary)
                    }
                }
                Byline(session.model)
                LaunchedEffect(answer) { firstFocus.requestWhenReady() }
            }
            is AskTurn.Confirming -> {
                Said(now.said, marked = true)
                Spacer(Modifier.height(14.dp))
                Text(
                    if (now.doing) stringResource(R.string.voice_starting) else confirmQuestion(now.deed),
                    style = LoungeTheme.typography.headline,
                    color = colors.limelight,
                    modifier = Modifier.semantics { heading(); liveRegion = LiveRegionMode.Polite },
                )
                if (now.more && !now.doing) {
                    Spacer(Modifier.height(10.dp))
                    Text(stringResource(R.string.ask_confirm_one_at_a_time), style = LoungeTheme.typography.body, color = colors.dust)
                }
                Spacer(Modifier.height(32.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                    LoungeButton(stringResource(R.string.ask_confirm_yes), onClick = { carryOut(now) }, focusRequester = firstFocus)
                    LoungeButton(stringResource(DesignR.string.common_cancel), onClick = ::leave, kind = ButtonKind.Secondary)
                }
                Byline(session.model)
                LaunchedEffect(now.deed) { firstFocus.requestWhenReady() }
            }
            is AskTurn.Failed -> {
                Said(now.said, marked = false)
                Spacer(Modifier.height(14.dp))
                Text(
                    stringResource(if (now.undone) R.string.ask_undone_title else R.string.ask_failed_title),
                    style = LoungeTheme.typography.headline,
                    color = colors.limelight,
                    modifier = Modifier.semantics { heading(); liveRegion = LiveRegionMode.Polite },
                )
                Spacer(Modifier.height(10.dp))
                Text(now.why ?: stringResource(if (now.undone) R.string.ask_undone_body else R.string.ask_failed_body), style = LoungeTheme.typography.body, color = colors.dust)
                Spacer(Modifier.height(32.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                    LoungeButton(stringResource(DesignR.string.common_try_again), onClick = { ask(now.said, spoken = false) }, focusRequester = firstFocus)
                    // Searching would not do what was asked for, so a thing left undone offers only to close.
                    if (now.undone) {
                        LoungeButton(stringResource(R.string.ask_close), onClick = onDismiss, kind = ButtonKind.Secondary)
                    } else {
                        LoungeButton(stringResource(R.string.ask_search_instead), onClick = { onSearch(now.said) }, kind = ButtonKind.Secondary)
                    }
                }
                LaunchedEffect(now) { firstFocus.requestWhenReady() }
            }
        }
    }
}

/** Says under an answer that an AI wrote it, and which model where that is known. */
@Composable
private fun Byline(model: String?) {
    Spacer(Modifier.height(24.dp))
    Text(
        if (model != null) stringResource(R.string.ask_byline_model, model) else stringResource(R.string.ask_byline),
        style = LoungeTheme.typography.caption,
        color = LoungeTheme.colors.dust,
    )
}

/**
 * The question for one thing to switch: on or off for what is one or the other, run for a scene,
 * press for the rest. A blind is open or closed, so it is asked about as a press too.
 */
internal fun confirmWords(switching: Switching): Int {
    val glyph = switching.thing.tile.glyph
    return when {
        switching.on == null && glyph in SET_OFF -> R.string.ask_confirm_run
        switching.on == null || glyph == BLIND -> R.string.ask_confirm_press
        switching.on -> R.string.ask_confirm_turn_on
        else -> R.string.ask_confirm_turn_off
    }
}

/** The glyph of a blind, which switches as a lamp does and is never said to be on or off. */
private const val BLIND = "blind"

/**
 * How a thing is named in [question]. One that is pressed, such as a lock, is named with the state
 * it is in, since the press may take it either way. In [chinese] the brackets are full-width.
 */
internal fun pressedName(switching: Switching, question: Int, chinese: Boolean = false): String {
    val tile = switching.thing.tile
    val state = tile.subtitle?.takeIf { question == R.string.ask_confirm_press && it.isNotBlank() }
    return when {
        state == null -> tile.title
        chinese -> "${tile.title}（$state）"
        else -> "${tile.title} ($state)"
    }
}

/** What the person is asked before Ask AI does [deed]: things that go different ways get a line for each way. */
@Composable
private fun confirmQuestion(deed: AskDeed): String {
    val resources = LocalResources.current
    return when (deed) {
        is AskDeed.Switch -> deed.each.groupBy { confirmWords(it) }.map { (question, those) ->
            resources.getString(question, quotedNames(resources, those.map { pressedName(it, question, inChinese(resources)) }))
        }.joinToString("\n")
        is AskDeed.Sleep -> if (deed.minutes == 0) stringResource(R.string.ask_confirm_sleep_off) else pluralStringResource(R.plurals.ask_confirm_sleep, deed.minutes, deed.minutes)
        is AskDeed.Tv -> stringResource(R.string.ask_confirm_tv, deed.control.label)
        AskDeed.Kids -> stringResource(R.string.ask_confirm_kids)
    }
}

/** The size each thing of an answer is drawn at: a size down when the row would be too wide. */
internal fun answerSizes(things: List<AskThing>): List<DpSize> {
    val usual = things.map { tileSize(it.kind, RowSize.M) }
    val wide = usual.fold(0.dp) { sum, s -> sum + s.width } + Dimens.gutter * (things.size - 1)
    return if (wide <= ANSWER_WIDTH) usual else things.map { tileSize(it.kind, RowSize.S) }
}

/** What was asked, small over the answer, with the mark that says an AI wrote what follows. */
@Composable
private fun ColumnScope.Said(said: String, marked: Boolean) {
    val colors = LoungeTheme.colors
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        Icon(LoungeIcons.Mic, contentDescription = null, tint = colors.dust, modifier = Modifier.size(24.dp))
        Text(said, style = LoungeTheme.typography.meta, color = colors.dust, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        if (marked) {
            Text(
                stringResource(R.string.ask_mark),
                style = LoungeTheme.typography.caption,
                color = colors.houselight,
                modifier = Modifier.clip(RoundedCornerShape(10.dp)).drawBehind { drawRect(colors.velvet.copy(alpha = 0.85f)) }.padding(horizontal = 14.dp, vertical = 5.dp),
            )
        }
    }
}

/** Says that the answer is being read out, in a line that keeps its place when it is not. */
@Composable
private fun Reading(speaking: Boolean) {
    val colors = LoungeTheme.colors
    val shown = animateFloatAsState(if (speaking) 1f else 0f, LoungeTheme.motion.settle(), label = "askReading")
    if (!speaking && shown.value <= 0.01f) return
    Spacer(Modifier.height(14.dp))
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        Icon(LoungeIcons.Volume, contentDescription = null, tint = colors.houselight.copy(alpha = shown.value), modifier = Modifier.size(24.dp))
        Text(stringResource(R.string.ask_reading), style = LoungeTheme.typography.meta, color = colors.houselight.copy(alpha = shown.value))
    }
}

/**
 * The things an answer shows, each a tile to open, with where it comes from under it. Down from
 * any of them lands on [below], whichever button happens to sit under the tile.
 */
@Composable
private fun AnswerTiles(things: List<AskThing>, sizes: List<DpSize>, firstFocus: FocusRequester, below: FocusRequester, onFocused: (Int) -> Unit, onOpen: (AskThing) -> Unit) {
    val colors = LoungeTheme.colors
    val focused = remember(things) { mutableIntStateOf(-1) }
    // Where a thing comes from is worth saying only when they do not all come from one place.
    val mixed = remember(things) { things.distinctBy { it.from }.size > 1 }
    Row(
        Modifier.focusGroup(),
        horizontalArrangement = Arrangement.spacedBy(Dimens.gutter),
        verticalAlignment = Alignment.Bottom,
    ) {
        things.forEachIndexed { index, thing ->
            val size = sizes.getOrElse(index) { tileSize(thing.kind, RowSize.M) }
            val lights = remember(things, index) {
                derivedStateOf {
                    val f = focused.intValue
                    when {
                        f == -1 -> Lights.Rested
                        kotlin.math.abs(index - f) == 1 -> Lights.Neighbour
                        else -> Lights.Rested
                    }
                }
            }
            Column(Modifier.width(size.width)) {
                TileView(
                    tile = thing.tile,
                    kind = thing.kind,
                    size = size,
                    lights = lights,
                    rowName = thing.from,
                    modifier = Modifier.focusProperties { down = below },
                    focusRequester = if (index == 0) firstFocus else null,
                    onFocused = { has, _ ->
                        if (has) {
                            focused.intValue = index
                            onFocused(index)
                        } else if (focused.intValue == index) {
                            focused.intValue = -1
                        }
                    },
                    onClick = { onOpen(thing) },
                    onLongPress = { onOpen(thing) },
                )
                // A poster carries no words of its own, so its title goes under it.
                if (thing.kind == TileKind.POSTER) {
                    Spacer(Modifier.height(12.dp))
                    Text(thing.tile.title, style = LoungeTheme.typography.meta, color = colors.limelight, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                // An app's banner says all there is to say.
                if (mixed && thing.kind != TileKind.APP_BANNER) {
                    Spacer(Modifier.height(if (thing.kind == TileKind.POSTER) 2.dp else 12.dp))
                    Text(thing.from, style = LoungeTheme.typography.caption, color = colors.dust, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
    }
}

/** A question to try or to ask, as a row to press. With [icon] it wears a glyph that lights with focus. */
@Composable
internal fun AskLine(text: String, modifier: Modifier = Modifier, icon: ImageVector? = null, onClick: () -> Unit) {
    val colors = LoungeTheme.colors
    val motion = LoungeTheme.motion
    val glowAlpha = LoungeTheme.visuals.glowAlpha
    var focused by remember { mutableStateOf(false) }
    val lift = animateFloatAsState(if (focused) 1f else 0f, if (focused) motion.snap() else motion.settle(), label = "askLine")
    Row(
        modifier
            .fillMaxWidth()
            .heightIn(min = 60.dp)
            .lightGlow(colors.houselight, { lift.value * glowAlpha * 0.5f }, cornerRadius = 12.dp)
            .drawBehind {
                val a = lift.value
                if (a > 0.001f) drawRoundRect(colors.curtainEdge.copy(alpha = colors.curtainEdge.alpha * a), cornerRadius = CornerRadius(12.dp.toPx()))
            }
            .clip(RoundedCornerShape(12.dp))
            .focusRim(colors, { lift.value }, 12.dp)
            .onFocusChanged { focused = it.isFocused }
            .tilePress(onClick, null)
            .focusable()
            .semantics(mergeDescendants = true) { role = Role.Button }
            .padding(horizontal = 20.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        if (icon != null) Icon(icon, contentDescription = null, tint = if (focused) colors.houselight else colors.dust, modifier = Modifier.size(28.dp))
        Text(text, style = LoungeTheme.typography.body, color = colors.limelight, maxLines = 2, overflow = TextOverflow.Ellipsis)
    }
}
