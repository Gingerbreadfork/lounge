package tv.lounge.feature.home.about

import android.content.Context
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.tv.material3.Text
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import tv.lounge.design.LoungeColors
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.design.R as DesignR
import tv.lounge.design.focusRim
import tv.lounge.platform.Prefs
import tv.lounge.update.UpdateManager
import tv.lounge.update.Version
import java.time.LocalDate
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Locale
import tv.lounge.feature.home.Overlay
import tv.lounge.feature.home.R
import tv.lounge.feature.home.ask.line
import tv.lounge.feature.home.comma
import tv.lounge.feature.home.screensaver.words
import tv.lounge.feature.home.search.plain
import tv.lounge.feature.home.sheets.SheetGroup
import tv.lounge.feature.home.sheets.SheetHeading
import tv.lounge.feature.home.sheets.SheetRow
import tv.lounge.feature.home.sheets.WHOLE
import tv.lounge.feature.home.title

/** Where the app carries one file of notes for each release, named by its version. */
internal const val NOTES_FOLDER = "whatsnew"

/** A run of words in a release's notes, with how it was marked. */
internal data class NoteSpan(val text: String, val strong: Boolean = false, val code: Boolean = false, val emphasis: Boolean = false)

/** One piece of a release's notes. */
internal sealed interface NoteBlock {
    /** A heading over the entries that follow, such as "What's fixed". */
    data class Heading(val text: String) : NoteBlock

    /** A paragraph, or one item of a list, under the bold words it opens with when it has such a [lead]. */
    data class Entry(val lead: String?, val spans: List<NoteSpan>, val listed: Boolean = false) : NoteBlock {
        val text: String get() = spans.joinToString("") { it.text }
    }
}

/** What one release brought, as its notes say it. */
internal data class ReleaseNotes(val version: String, val released: LocalDate?, val blocks: List<NoteBlock>) {
    /** The sentence the notes open with, which says what the release is about. */
    val opening: String? get() = (blocks.firstOrNull() as? NoteBlock.Entry)?.takeIf { it.lead == null && !it.listed }?.text
}

private val RELEASED = Regex("""<!--\s*released\s+(\d{4}-\d{2}-\d{2})\s*-->""")
private val HEADING = Regex("""^#{1,6}\s+(.+?)\s*#*$""")
private val LISTED = Regex("""^\s*[-*]\s+(.+)$""")
private val CHANGES_LINK = Regex("""^\*\*Full (Changelog|list of changes):?\*\*:?\s*https?://\S+$""")
private val LEAD = Regex("""^\*\*([^*]+?[.:!?])\*\*\s+(.+)$""", RegexOption.DOT_MATCHES_ALL)
private val MARKS = Regex("""\*\*(.+?)\*\*|`([^`]+)`|\[([^\]]+)]\([^)]*\)|(?<![*\w])\*([^*\s][^*]*?)\*(?![*\w])""")

/**
 * Reads a release's notes from the few marks they are written with: headings, paragraphs, lists,
 * bold, code and links, of which a link keeps only its words. The line that links to the list of
 * commits is left out, since a TV cannot follow it.
 */
internal fun parseNotes(version: String, text: String): ReleaseNotes {
    val released = RELEASED.find(text)?.let { runCatching { LocalDate.parse(it.groupValues[1]) }.getOrNull() }
    val blocks = ArrayList<NoteBlock>()
    val open = StringBuilder()
    var listed = false
    fun close() {
        val said = open.toString().trim()
        open.clear()
        if (said.isEmpty()) return
        val lead = LEAD.find(said)
        blocks += if (lead != null) {
            NoteBlock.Entry(lead.groupValues[1].trimEnd('.', ':').trim(), spans(lead.groupValues[2]), listed)
        } else {
            NoteBlock.Entry(null, spans(said), listed)
        }
    }
    for (raw in text.replace("\r", "").lines()) {
        val line = raw.trim()
        val heading = HEADING.find(line)
        val item = LISTED.find(raw)
        when {
            line.isEmpty() || line.startsWith("<!--") || CHANGES_LINK.matches(line) -> close()
            heading != null -> {
                close()
                blocks += NoteBlock.Heading(spans(heading.groupValues[1]).joinToString("") { it.text })
            }
            item != null -> {
                close()
                listed = true
                open.append(item.groupValues[1])
            }
            else -> {
                // A line after a blank one starts a paragraph. Any other carries on what is open.
                if (open.isEmpty()) listed = false else open.append(' ')
                open.append(line)
            }
        }
    }
    close()
    return ReleaseNotes(version, released, blocks)
}

/** The words of a line with its marks read off them. */
private fun spans(line: String): List<NoteSpan> {
    val out = ArrayList<NoteSpan>()
    var at = 0
    for (mark in MARKS.findAll(line)) {
        if (mark.range.first > at) out += NoteSpan(line.substring(at, mark.range.first))
        val (strong, code, link, emphasis) = mark.destructured
        out += when {
            strong.isNotEmpty() -> NoteSpan(strong, strong = true)
            code.isNotEmpty() -> NoteSpan(code, code = true)
            link.isNotEmpty() -> NoteSpan(link)
            else -> NoteSpan(emphasis, emphasis = true)
        }
        at = mark.range.last + 1
    }
    if (at < line.length) out += NoteSpan(line.substring(at))
    return out
}

/** A version's numbers without anything a build adds after them, which is what a notes file is named by. */
internal fun plainVersion(version: String): String = Version.parse(version)?.let { "${it.major}.${it.minor}.${it.patch}" } ?: version

/** Every release's notes the app carries, the newest first. */
internal fun bundledNotes(context: Context): List<ReleaseNotes> =
    context.assets.list(NOTES_FOLDER).orEmpty()
        .filter { it.endsWith(".md") && Version.parse(it.removeSuffix(".md")) != null }
        .sortedByDescending { Version.parse(it.removeSuffix(".md")) }
        .mapNotNull { name -> runCatching { parseNotes(name.removeSuffix(".md"), context.assets.open("$NOTES_FOLDER/$name").bufferedReader().use { it.readText() }) }.getOrNull() }

/** What the Settings list shows of What's new: the version on this TV, whether its notes are unread, and the way in. */
internal class WhatsNewRow(val version: String, val unread: Boolean, val open: () -> Unit)

internal val LocalWhatsNewRow = compositionLocalOf { WhatsNewRow("", false) {} }

/** What's new in the list Settings opens on. */
@Composable
internal fun WhatsNewSettingsRow(focusRequester: FocusRequester?) {
    val colors = LoungeTheme.colors
    val row = LocalWhatsNewRow.current
    SheetRow(
        icon = LoungeIcons.Info,
        title = stringResource(R.string.whats_new_title),
        subtitle = stringResource(R.string.whats_new_row_about),
        subtitleLines = WHOLE,
        value = if (row.unread) stringResource(R.string.whats_new_unread) else row.version.ifEmpty { null },
        accent = if (row.unread) colors.houselight else colors.dust,
        onClick = row.open,
        focusRequester = focusRequester,
    )
}

/**
 * What's new: the notes of the version on this TV, or of [version] when one is asked for, and
 * under the first the releases before it, each a row that opens its own. A release waiting to be
 * installed is listed above them with the notes it was published with.
 */
@Composable
internal fun WhatsNewSheet(version: String?, updates: UpdateManager, prefs: Prefs, onRelease: (String) -> Unit, firstFocus: FocusRequester, cameFrom: Overlay?) {
    val context = LocalContext.current
    val here = remember { plainVersion(updates.currentVersion) }
    val all by produceState<List<ReleaseNotes>?>(null) { value = withContext(Dispatchers.IO) { bundledNotes(context) } }
    val state by updates.state.collectAsStateWithLifecycle()
    val waiting = remember(state.release) {
        state.release?.takeIf { release -> Version.parse(here)?.let { release.version > it } == true }?.let { parseNotes(it.version.toString(), it.notes) }
    }
    val bundled = all ?: return
    val asked = version ?: here
    val shown = bundled.firstOrNull { it.version == asked } ?: waiting?.takeIf { it.version == asked }
    // The notes of this TV's own version have been seen once they have been opened.
    LaunchedEffect(version, shown) { if (version == null && shown != null) prefs.setNotesSeen(here) }
    WhatsNewContent(
        notes = shown,
        asked = asked,
        current = version == null,
        installed = waiting?.version != asked,
        waiting = waiting.takeIf { version == null },
        earlier = if (version == null) bundled.filter { it.version != asked } else emptyList(),
        english = stringResource(DesignR.string.language_tag).startsWith("en"),
        onRelease = onRelease,
        firstFocus = firstFocus,
        returnTo = (cameFrom as? Overlay.WhatsNew)?.version,
    )
}

/** The sheet's contents for notes already in hand. */
@Composable
internal fun WhatsNewContent(
    notes: ReleaseNotes?,
    asked: String,
    /** These are the notes of the version on this TV, reached from Settings. */
    current: Boolean,
    installed: Boolean,
    waiting: ReleaseNotes?,
    earlier: List<ReleaseNotes>,
    english: Boolean,
    onRelease: (String) -> Unit,
    firstFocus: FocusRequester,
    /** The release whose notes were just left, whose row takes focus again. */
    returnTo: String? = null,
) {
    val colors = LoungeTheme.colors
    val locale = LocalConfiguration.current.locales[0] ?: Locale.getDefault()
    val long = remember(locale) { DateTimeFormatter.ofLocalizedDate(FormatStyle.LONG).withLocale(locale) }
    val short = remember(locale) { DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM).withLocale(locale) }
    val name = "Lounge $asked"
    val dated = listOfNotNull(name.takeIf { current }, notes?.released?.format(long), stringResource(R.string.whats_new_not_installed).takeIf { !installed }).joinToString(comma(LocalResources.current)).ifEmpty { null }
    SheetHeading(if (current) stringResource(R.string.whats_new_title) else name, dated)
    val returning = returnTo != null && (waiting?.version == returnTo || earlier.any { it.version == returnTo })
    var first = !returning
    if (notes == null || notes.blocks.isEmpty()) {
        Text(stringResource(R.string.whats_new_none), style = LoungeTheme.typography.meta, color = colors.dust)
    } else {
        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            if (!english) Text(stringResource(R.string.whats_new_in_english), style = LoungeTheme.typography.caption, color = colors.dust, modifier = Modifier.padding(start = 20.dp, bottom = 8.dp))
            for (block in notes.blocks) {
                when (block) {
                    is NoteBlock.Heading -> SheetGroup(block.text)
                    is NoteBlock.Entry -> {
                        NoteEntry(block, colors, firstFocus.takeIf { first })
                        first = false
                    }
                }
            }
        }
    }
    if (waiting != null) {
        SheetGroup(stringResource(R.string.whats_new_waiting))
        ReleaseRow(waiting, short, onRelease, firstFocus.takeIf { first || returnTo == waiting.version })
        first = false
    }
    if (earlier.isNotEmpty()) {
        SheetGroup(stringResource(R.string.whats_new_earlier))
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            for (release in earlier) {
                ReleaseRow(release, short, onRelease, firstFocus.takeIf { first || returnTo == release.version })
                first = false
            }
        }
    }
}

/** A release as a row that opens its notes: its name, what it was about and when it came out. */
@Composable
private fun ReleaseRow(release: ReleaseNotes, date: DateTimeFormatter, onRelease: (String) -> Unit, focusRequester: FocusRequester?) {
    SheetRow(
        icon = null,
        title = "Lounge ${release.version}",
        subtitle = release.opening,
        value = release.released?.format(date),
        onClick = { onRelease(release.version) },
        focusRequester = focusRequester,
    )
}

/**
 * One paragraph of the notes. It takes focus so the remote can step through a long page, and the
 * one in focus is lit for reading while the rest stay dim.
 */
@Composable
private fun NoteEntry(entry: NoteBlock.Entry, colors: LoungeColors, focusRequester: FocusRequester?) {
    val motion = LoungeTheme.motion
    var focused by remember { mutableStateOf(false) }
    val lift = animateFloatAsState(if (focused) 1f else 0f, if (focused) motion.snap() else motion.settle(), label = "noteLift")
    val words = remember(entry, focused, colors) { entry.spans.styled(if (focused) colors.limelight else colors.dust, colors.limelight) }
    Column(
        Modifier
            .then(if (focusRequester != null) Modifier.focusRequester(focusRequester) else Modifier)
            .fillMaxWidth()
            .drawBehind {
                val a = lift.value
                if (a > 0.001f) drawRoundRect(colors.curtainEdge.copy(alpha = colors.curtainEdge.alpha * a), cornerRadius = CornerRadius(16.dp.toPx()))
            }
            .clip(RoundedCornerShape(16.dp))
            .focusRim(colors, { lift.value }, 16.dp)
            .onFocusChanged { focused = it.isFocused }
            .focusable()
            .semantics(mergeDescendants = true) {}
            .padding(horizontal = 20.dp, vertical = 14.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        if (entry.lead != null) Text(entry.lead, style = LoungeTheme.typography.title, color = colors.limelight)
        Text(words, style = LoungeTheme.typography.meta)
    }
}

/** The spans as text to draw: bold words in [strong], code in a fixed-width face, the rest in [plain]. */
private fun List<NoteSpan>.styled(plain: androidx.compose.ui.graphics.Color, strong: androidx.compose.ui.graphics.Color): AnnotatedString = buildAnnotatedString {
    for (span in this@styled) {
        val style = when {
            span.strong -> SpanStyle(color = strong, fontWeight = FontWeight.SemiBold)
            span.code -> SpanStyle(color = plain, fontFamily = FontFamily.Monospace)
            span.emphasis -> SpanStyle(color = plain, fontStyle = FontStyle.Italic)
            else -> SpanStyle(color = plain)
        }
        withStyle(style) { append(span.text) }
    }
}
