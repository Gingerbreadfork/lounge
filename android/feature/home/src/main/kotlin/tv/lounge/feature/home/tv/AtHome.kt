package tv.lounge.feature.home.tv

import android.content.res.Resources
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import tv.lounge.core.HomeSnapshot
import tv.lounge.core.Performed
import tv.lounge.core.Tile
import tv.lounge.design.LoungeGlyphs
import tv.lounge.design.LoungeTheme
import tv.lounge.design.R as DesignR
import tv.lounge.design.sounds
import tv.lounge.feature.home.PendingPresses
import tv.lounge.feature.home.friendlyError
import tv.lounge.feature.home.sheets.SheetRow
import tv.lounge.feature.home.sheets.WHOLE
import tv.lounge.feature.home.title

/** Most things at home the TV controls list over another app. */
internal const val MOST_SWITCHES = 8

/** The glyphs of things a press only switches. */
internal val SWITCHED = setOf("light", "plug", "toggle", "fan", "humidity", "blind")

/** The glyphs of things a press sets off, which are neither on nor off. */
internal val SET_OFF = setOf("scene", "script")

/**
 * Whether a press of [tile] switches something at home and does no more. What the thing is has to
 * be known by its glyph, so a lock, an alarm or a door is never among them, nor anything unnamed.
 */
internal fun switchesInOnePress(tile: Tile): Boolean =
    tile.action.startsWith("open:") && ((tile.glyph in SWITCHED && tile.on != null) || tile.glyph in SET_OFF)

/**
 * What the home screen has that switches with one press, in the home's own order. A thing shown
 * in two rows offers the same sheet from both, and is listed once.
 */
internal fun switchesAtHome(snapshot: HomeSnapshot): List<Tile> =
    snapshot.rows.asSequence().flatMap { it.tiles }.filter(::switchesInOnePress).distinctBy { it.more ?: it.id }.take(MOST_SWITCHES).toList()

/** Whether [snapshot] says something else of [tile] than [tile] itself does. */
internal fun saysOtherwise(snapshot: HomeSnapshot, tile: Tile): Boolean {
    val now = snapshot.rows.firstNotNullOfOrNull { row -> row.tiles.firstOrNull { it.id == tile.id } }
    return now == null || now.on != tile.on || now.subtitle != tile.subtitle
}

/** Presses things at home, and keeps how each last press went for its row to say. */
@Stable
internal class SwitchRuns(
    private val snapshots: StateFlow<HomeSnapshot>,
    private val perform: (String) -> Result<Performed>,
    private val resources: Resources,
    private val scope: CoroutineScope,
) {
    private val runs = mutableStateMapOf<String, RunState>()
    private val going = HashMap<String, Job>()
    private val asking = HashSet<String>()

    /** How the last press of [tile] went, or null once the tile speaks for itself. */
    fun of(tile: Tile): RunState? = runs[tile.id]

    /** Does what [tile] does, and calls [done] once it has. */
    fun press(tile: Tile, done: () -> Unit = {}) {
        if (!asking.add(tile.id)) return
        going.remove(tile.id)?.cancel()
        runs[tile.id] = RunState.Running
        going[tile.id] = scope.launch {
            val answer = withContext(Dispatchers.IO) { perform(tile.action) }
            asking.remove(tile.id)
            answer.onFailure {
                // A failure stays with its row until it is pressed again, so there is time to read it.
                runs[tile.id] = RunState.Failed(friendlyError(resources, it, tile.title))
                return@launch
            }
            done()
            val said = answer.getOrNull()?.say
            // What is on or off shows how it went once its new state is back from the home.
            val told = said == null && tile.on != null && withTimeoutOrNull(PendingPresses.SETTLES_MS) { snapshots.first { saysOtherwise(it, tile) } } != null
            if (!told) {
                runs[tile.id] = RunState.Done(said.orEmpty())
                delay(SENT_MS)
            }
            runs.remove(tile.id)
        }
    }
}

@Composable
internal fun rememberSwitchRuns(snapshots: StateFlow<HomeSnapshot>, perform: (String) -> Result<Performed>): SwitchRuns {
    val resources = LocalResources.current
    val scope = rememberCoroutineScope()
    return remember(snapshots, resources) { SwitchRuns(snapshots, perform, resources, scope) }
}

/** One of the home's tiles as a row: how it stands, and OK does what the tile does. */
@Composable
internal fun TileRow(tile: Tile, runs: SwitchRuns, icon: ImageVector = tile.glyph?.let(LoungeGlyphs::named) ?: LoungeGlyphs.Thing, done: () -> Unit = {}) {
    val colors = LoungeTheme.colors
    val sounds = LoungeTheme.sounds
    val run = runs.of(tile)
    val stands = tile.subtitle ?: tile.on?.let { stringResource(if (it) DesignR.string.common_on else DesignR.string.common_off) }
    SheetRow(
        icon = icon,
        title = tile.title,
        subtitle = (run as? RunState.Failed)?.reason ?: (run as? RunState.Done)?.output?.ifEmpty { null },
        subtitleLines = WHOLE,
        value = runValue(run, stands),
        accent = runAccent(run, if (tile.on == true) colors.houselight else colors.dust),
        onClick = { sounds?.tick(); runs.press(tile, done) },
    )
}
