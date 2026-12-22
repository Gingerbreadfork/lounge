package tv.lounge.feature.home

import android.content.Context
import android.content.pm.LauncherApps
import android.content.pm.ShortcutInfo
import android.content.res.Resources
import android.os.Process
import androidx.annotation.StringRes
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.slideInHorizontally
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.content.res.ResourcesCompat
import androidx.core.graphics.drawable.toBitmap
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.tv.material3.Text
import coil3.compose.AsyncImage
import kotlin.math.roundToInt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import tv.lounge.core.Tile
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.design.R as DesignR
import tv.lounge.power.PowerAction
import tv.lounge.power.PowerSetup
import tv.lounge.power.PowerStatus
import tv.lounge.power.PrivilegedException
import tv.lounge.feature.home.about.shown
import tv.lounge.feature.home.kids.neverHeld
import tv.lounge.feature.home.screensaver.words
import tv.lounge.feature.home.sheets.SheetRow
import tv.lounge.feature.home.tv.label

/**
 * One menu entry; [detail] is a second line that says what the action does, for the ones that need it.
 * [named] fills the place in a label that has one. An app's own shortcut brings its [words] and
 * [picture], shown as the app gave them in place of [label] and [icon].
 */
data class MenuItem(
    @StringRes val label: Int,
    val icon: androidx.compose.ui.graphics.vector.ImageVector,
    val destructive: Boolean = false,
    @StringRes val detail: Int? = null,
    val named: String? = null,
    val words: String? = null,
    val picture: ImageBitmap? = null,
    val onSelect: () -> Unit,
)

/**
 * The long-press menu: a `curtain` popover beside the tile (DESIGN.md §5.4). It grows from the edge
 * facing the tile over `snap`; the room dims with house lights instead of a scrim and the tile
 * stays lit. Back, or the Menu key that opened it, closes it and returns focus to the tile.
 */
@Composable
fun TileMenuPopover(
    tile: Tile,
    anchor: Rect,
    items: List<MenuItem>,
    visibleState: MutableTransitionState<Boolean>,
    onDismiss: () -> Unit,
) {
    val colors = LoungeTheme.colors
    val motion = LoungeTheme.motion
    val firstFocus = remember { FocusRequester() }
    val leaving = !visibleState.targetState
    val density = androidx.compose.ui.platform.LocalDensity.current
    val screenWidth = androidx.compose.ui.platform.LocalWindowInfo.current.containerSize.width
    val pane = stringResource(R.string.tile_menu_pane_title, tile.title)
    // Where the menu was first placed. Rows that join it later grow it down to the bottom margin
    // and it scrolls inside from there, so the row in focus never moves.
    val placedTop = remember(anchor) { intArrayOf(UNPLACED) }
    val scroll = rememberScrollState()

    Box(Modifier.fillMaxSize()) {
        Layout(
            content = {
                // Placed to the right of the tile unless it would run off the screen; the
                // transform origin follows, so the menu always grows out of the tile's side.
                val toRight = with(density) { anchor.right + (24.dp * 2 + MenuWidth).toPx() <= screenWidth - 48.dp.toPx() }
                AnimatedVisibility(
                    visibleState,
                    enter = fadeIn(motion.snap()) +
                        scaleIn(motion.snap(), initialScale = 0.96f, transformOrigin = TransformOrigin(if (toRight) 0f else 1f, 0.15f)) +
                        slideInHorizontally(motion.snap()) { full -> if (toRight) -(full * 8 / 480) else (full * 8 / 480) },
                    exit = fadeOut(motion.timed(90)),
                ) {
                    Column(
                        Modifier
                            .width(MenuWidth)
                            .clip(RoundedCornerShape(16.dp))
                            .background(colors.curtain)
                            .semantics { paneTitle = pane }
                            .onPreviewKeyEvent { e -> if ((e.isBack() || e.isMenu()) && e.type == KeyEventType.KeyUp) { onDismiss(); true } else false }
                            .focusProperties { canFocus = !leaving }
                            .trapFocus(leaving)
                            .focusGroup()
                            // A long menu at large text scrolls rather than running off the screen.
                            .heightIn(max = 900.dp),
                    ) {
                        Column(
                            Modifier
                                .weight(1f, fill = false)
                                .verticalScroll(scroll)
                                .padding(MenuPadding),
                            verticalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            Row(
                                Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(12.dp),
                            ) {
                                tile.iconPath?.let { icon ->
                                    AsyncImage(model = icon, contentDescription = null, contentScale = ContentScale.Fit, modifier = Modifier.size(40.dp).clip(RoundedCornerShape(10.dp)))
                                }
                                Text(
                                    tile.title,
                                    style = LoungeTheme.typography.title,
                                    color = colors.limelight,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                    modifier = Modifier.semantics { heading() },
                                )
                            }
                            items.forEachIndexed { i, item ->
                                SheetRow(
                                    icon = item.icon.takeIf { item.picture == null },
                                    leading = item.picture?.let { picture -> { Image(picture, contentDescription = null, modifier = Modifier.size(ShortcutIcon).clip(RoundedCornerShape(7.dp))) } },
                                    title = item.words ?: if (item.named != null) stringResource(item.label, item.named) else stringResource(item.label),
                                    subtitle = item.detail?.let { stringResource(it) },
                                    subtitleLines = 2,
                                    accent = if (item.destructive) colors.ember else colors.dust,
                                    onClick = { item.onSelect(); onDismiss() },
                                    focusRequester = if (i == 0) firstFocus else null,
                                    height = 56.dp,
                                )
                            }
                        }
                        // Kept once the menu scrolls at all, so the chevron coming and going resizes nothing.
                        // Only the padding under the last row does not count as more.
                        if (scroll.maxValue in 1 until Int.MAX_VALUE) {
                            val padding = with(density) { MenuPadding.roundToPx() }
                            MoreBelow { scroll.maxValue - scroll.value > padding }
                        }
                    }
                }
            },
        ) { measurables, constraints ->
            // Once the exit has finished the popover has no content to place.
            val menu = measurables.firstOrNull() ?: return@Layout layout(constraints.maxWidth, constraints.maxHeight) {}
            val margin = 54.dp.roundToPx()
            val pinned = placedTop[0]
            val room = if (pinned == UNPLACED) constraints.maxHeight else (constraints.maxHeight - margin - pinned).coerceAtLeast(0)
            // A menu a little shorter than its tile takes the tile's height, so no sliver of the tiles behind shows under it.
            val tileHeight = anchor.height.roundToInt()
            val short = tileHeight - menu.minIntrinsicHeight(constraints.maxWidth)
            val tall = if (short in 1..SliverMax.roundToPx()) tileHeight.coerceAtMost(room) else 0
            val placeable = menu.measure(constraints.copy(minWidth = 0, minHeight = tall, maxHeight = room))
            val gap = 24.dp.roundToPx()
            var x = (anchor.right + gap).toInt()
            if (x + placeable.width > constraints.maxWidth - 48.dp.roundToPx()) x = (anchor.left - gap - placeable.width).toInt()
            var y = anchor.top.toInt()
            if (y + placeable.height > constraints.maxHeight - margin) y = constraints.maxHeight - margin - placeable.height
            if (y < margin) y = margin
            if (pinned == UNPLACED) placedTop[0] = y else y = pinned
            layout(constraints.maxWidth, constraints.maxHeight) { placeable.place(x.coerceAtLeast(0), y) }
        }
    }
    LaunchedEffect(Unit) { firstFocus.requestWhenReady() }
}

/** Wide enough for the longest item, "Pin to the front of Your apps", on one line. */
private val MenuWidth = 480.dp

/** How much shorter than its tile a menu may be and still be stretched to the tile's height. */
private val SliverMax = 32.dp

private const val UNPLACED = Int.MIN_VALUE

/**
 * The foot of a menu that scrolls: a chevron like a setting's `‹ ›`, turned to point down, while
 * more lies below. It sits under the rows and never over them, wherever the last one ends.
 */
@Composable
private fun MoreBelow(shown: () -> Boolean) {
    Box(Modifier.fillMaxWidth().height(MoreBelowHeight), contentAlignment = Alignment.Center) {
        if (shown()) {
            Text(
                "›",
                style = LoungeTheme.typography.meta,
                color = LoungeTheme.colors.dust,
                modifier = Modifier.rotate(90f).testTag(MORE_BELOW_TAG),
            )
        }
    }
}

private val MoreBelowHeight = 28.dp

private val MenuPadding = 12.dp

internal const val MORE_BELOW_TAG = "tile_menu_more_below"

/** The size a shortcut's picture is drawn at, and read at, so it is never scaled down. */
private val ShortcutIcon = 28.dp

/** Whether tiles have menus at all. Kids mode has none, so a press held long is still a press there. */
val LocalTileMenus = staticCompositionLocalOf { true }

/** Whether holding OK on [tile] opens a menu: a tile that only opens a screen or the TV's own controls has nothing to pin or hide. */
fun hasMenu(tile: Tile): Boolean = !tile.id.startsWith("control:") && !tile.id.startsWith("search:") && tile.id != "device:tv"

/** What each pin does, in the menu and on the phone, so the word "pin" never stands alone. */
object PinWords {
    @StringRes val PIN_APP = R.string.tile_menu_pin_app
    @StringRes val PIN_APP_DETAIL = R.string.tile_menu_pin_app_detail
    @StringRes val UNPIN_APP = R.string.tile_menu_unpin_app
    @StringRes val UNPIN_APP_DETAIL = R.string.tile_menu_unpin_app_detail
    @StringRes val PIN_STAGE = R.string.tile_menu_pin_stage
    @StringRes val PIN_STAGE_DETAIL = R.string.tile_menu_pin_stage_detail
    @StringRes val UNPIN_STAGE = R.string.tile_menu_unpin_stage
    @StringRes val UNPIN_STAGE_DETAIL = R.string.tile_menu_unpin_stage_detail
    @StringRes val HIDE_DETAIL = R.string.tile_menu_hide_detail
    @StringRes val SHOW = DesignR.string.common_show
    @StringRes val SHOW_DETAIL = R.string.tile_menu_show_detail
    @StringRes val HIDE_ALL_FROM_DETAIL = R.string.tile_menu_hide_all_from_detail
    @StringRes val HIDE_ROW = R.string.tile_menu_hide_row
    @StringRes val HIDE_ROW_DETAIL = R.string.tile_menu_hide_row_detail
}

/**
 * Menu items for a tile, by what it is and where it sits. [rowTitle] names the home row the tile
 * sits in, and is null for the Stage and for search results. An app hidden from every row offers
 * Show and what an app always can.
 */
fun menuItemsFor(
    tile: Tile,
    rowId: String,
    rowTitle: String?,
    isPinned: Boolean,
    canMoveLeft: Boolean,
    canMoveRight: Boolean,
    isStagePinned: Boolean,
    onHide: () -> Unit,
    onShow: () -> Unit,
    onHideAllFrom: () -> Unit,
    onHideRow: () -> Unit,
    onPin: () -> Unit,
    onUnpin: () -> Unit,
    onMoveLeft: () -> Unit,
    onMoveRight: () -> Unit,
    onPinStage: () -> Unit,
    /** Whether the home has its Stage. Without it nothing new is pinned there. */
    stageShown: Boolean = true,
    onUnpinStage: () -> Unit,
    onAppInfo: () -> Unit,
    onUninstall: () -> Unit,
    onPlay: () -> Unit,
    onDismissNotice: () -> Unit,
    onGuide: () -> Unit,
    onAdjust: () -> Unit = {},
    /** The name of the group whose row the tile sits in, or null in any other row. */
    groupName: String? = null,
    onGroups: () -> Unit = {},
    onRename: () -> Unit = {},
    onRemoveFromGroup: () -> Unit = {},
    onEditGroup: () -> Unit = {},
    onMarkWatched: () -> Unit = {},
    /** Whether Power Setup can stop this app now, as [canForceStop] decides. */
    canForceStop: Boolean = false,
    onForceStop: () -> Unit = {},
    /** The app's own shortcuts, as [shortcutsShown] chose them. */
    shortcuts: List<AppShortcut> = emptyList(),
    onShortcut: (AppShortcut) -> Unit = {},
): List<MenuItem> {
    val isApp = tile.id.startsWith("app:")
    val items = mutableListOf<MenuItem>()
    // Force stop and the shortcuts are known only after the menu opens, so they come last and
    // move no row that was already there.
    fun appRows() {
        items += MenuItem(R.string.tile_menu_app_info, LoungeIcons.Info, onSelect = onAppInfo)
        items += MenuItem(R.string.tile_menu_play_store, LoungeIcons.Play, onSelect = onPlay)
        items += MenuItem(R.string.tile_menu_uninstall, LoungeIcons.Trash, destructive = true, onSelect = onUninstall)
        if (canForceStop) items += MenuItem(R.string.tile_menu_force_stop, LoungeIcons.Power, detail = R.string.tile_menu_force_stop_detail, onSelect = onForceStop)
        for (shortcut in shortcuts) {
            items += MenuItem(ResourcesCompat.ID_NULL, LoungeIcons.Play, words = shortcut.label, picture = shortcut.icon) { onShortcut(shortcut) }
        }
    }
    if (tile.id.startsWith("notice:")) {
        items += MenuItem(R.string.tile_menu_dismiss_notice, LoungeIcons.Hide, onSelect = onDismissNotice)
        return items
    }
    if (tile.hidden) {
        items += MenuItem(PinWords.SHOW, LoungeIcons.Show, detail = PinWords.SHOW_DETAIL, onSelect = onShow)
        if (isApp) appRows()
        return items
    }
    if (isApp && rowId == "apps") {
        if (isPinned) {
            if (canMoveLeft) items += MenuItem(R.string.tile_menu_move_left, LoungeIcons.Move, onSelect = onMoveLeft)
            if (canMoveRight) items += MenuItem(R.string.tile_menu_move_right, LoungeIcons.Move, onSelect = onMoveRight)
            items += MenuItem(PinWords.UNPIN_APP, LoungeIcons.Pin, detail = PinWords.UNPIN_APP_DETAIL, onSelect = onUnpin)
        } else {
            items += MenuItem(PinWords.PIN_APP, LoungeIcons.Pin, detail = PinWords.PIN_APP_DETAIL, onSelect = onPin)
        }
    } else if (isApp && rowId == "allapps") {
        items += if (isPinned) {
            MenuItem(PinWords.UNPIN_APP, LoungeIcons.Pin, detail = PinWords.UNPIN_APP_DETAIL, onSelect = onUnpin)
        } else {
            MenuItem(PinWords.PIN_APP, LoungeIcons.Pin, detail = PinWords.PIN_APP_DETAIL, onSelect = onPin)
        }
    } else if (isApp && groupName != null) {
        if (canMoveLeft) items += MenuItem(R.string.tile_menu_move_left, LoungeIcons.Move, onSelect = onMoveLeft)
        if (canMoveRight) items += MenuItem(R.string.tile_menu_move_right, LoungeIcons.Move, onSelect = onMoveRight)
        items += MenuItem(R.string.tile_menu_remove_from_group, LoungeIcons.Apps, named = groupName, onSelect = onRemoveFromGroup)
    }
    // What a control's one press does not reach is a sheet away, and comes first.
    if (tile.more != null) items += MenuItem(R.string.tile_menu_adjust, LoungeIcons.Settings, onSelect = onAdjust)
    if (isApp) items += MenuItem(R.string.tile_menu_groups, LoungeIcons.Apps, detail = R.string.tile_menu_groups_detail, onSelect = onGroups)
    if (isApp) items += MenuItem(R.string.tile_menu_rename, LoungeIcons.Text, detail = R.string.tile_menu_rename_detail, onSelect = onRename)
    if (tile.id.startsWith("chan:")) items += MenuItem(DesignR.string.common_tv_guide, LoungeIcons.Guide, onSelect = onGuide)
    if (isStagePinned) {
        items += MenuItem(PinWords.UNPIN_STAGE, LoungeIcons.Pin, detail = PinWords.UNPIN_STAGE_DETAIL, onSelect = onUnpinStage)
    } else if (stageShown && tile.action.isNotEmpty() && tile.glyph == null) {
        // The Stage is for what can be opened, which a tile to read and a control cannot.
        items += MenuItem(PinWords.PIN_STAGE, LoungeIcons.Pin, detail = PinWords.PIN_STAGE_DETAIL, onSelect = onPinStage)
    }
    // Only something to continue can be done with.
    if (tile.provider != null) items += MenuItem(R.string.tile_menu_mark_watched, LoungeIcons.Check, detail = R.string.tile_menu_mark_watched_detail, onSelect = onMarkWatched)
    items += MenuItem(DesignR.string.common_hide, LoungeIcons.Hide, detail = PinWords.HIDE_DETAIL, onSelect = onHide)
    // Only something to continue says where it comes from.
    tile.providerName?.let { name ->
        items += MenuItem(R.string.tile_menu_hide_all_from, LoungeIcons.Hide, detail = PinWords.HIDE_ALL_FROM_DETAIL, named = name, onSelect = onHideAllFrom)
    }
    if (rowTitle != null) items += MenuItem(PinWords.HIDE_ROW, LoungeIcons.Rows, detail = PinWords.HIDE_ROW_DETAIL, onSelect = onHideRow)
    if (groupName != null) items += MenuItem(R.string.tile_menu_edit_group, LoungeIcons.Rows, detail = R.string.tile_menu_edit_group_detail, onSelect = onEditGroup)
    if (isApp) appRows()
    return items
}

/** One of an app's own shortcuts, as Android gives them to the TV's home screen. [declared] is one from the app's manifest. */
data class AppShortcut(
    val packageName: String,
    val id: String,
    val label: String,
    val declared: Boolean,
    val rank: Int,
    val enabled: Boolean = true,
    val icon: ImageBitmap? = null,
)

/** The most of an app's shortcuts its menu lists. */
internal const val MENU_SHORTCUTS = 4

/** The shortcuts a menu lists: enabled ones with a name, those from the app's manifest first, each kind in the app's own order. */
internal fun shortcutsShown(all: List<AppShortcut>): List<AppShortcut> =
    all.filter { it.enabled && it.label.isNotBlank() }
        .sortedWith(compareBy<AppShortcut> { !it.declared }.thenBy { it.rank })
        .take(MENU_SHORTCUTS)

/**
 * Whether an app's menu offers Force stop: only through Power Setup, never in Kids mode, and never
 * for an app [neverStopped] names, which is read only when the rest allows it.
 */
internal fun canForceStop(packageName: String, powerReady: Boolean, kids: Boolean, neverStopped: () -> Set<String>): Boolean =
    powerReady && !kids && packageName !in neverStopped()

/** What an app's menu adds after its other rows, once Android has been asked. */
internal data class AppMenuExtras(val forceStop: PowerAction? = null, val shortcuts: List<AppShortcut> = emptyList())

/**
 * The apps Force stop is never offered for: those Kids mode never holds closed, which keep the TV
 * usable, Shizuku among them since Power Setup may run through it. Kept from the last reading so a
 * menu can decide in its first frame.
 */
internal object NeverStopped {
    @Volatile var known: Set<String>? = null
        private set

    /** Reads the list again. It asks the package manager, so call it off the main thread. */
    fun read(context: Context): Set<String> = neverHeld(context).also { known = it }
}

/** Reads [NeverStopped] each time the home comes to the front, as a new keyboard or home screen is chosen elsewhere. */
@Composable
internal fun KeepNeverStopped() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { scope.launch(Dispatchers.IO) { runCatching { NeverStopped.read(context) } } }
}

/**
 * What [tile]'s menu adds: Force stop where Power Setup can do it, and the app's own shortcuts
 * where Android shows them to Lounge. Force stop is decided in the first frame where the status
 * and [NeverStopped] are known; the rest is asked off the main thread and joins after. Nothing for
 * a tile that is not an app.
 */
@Composable
internal fun rememberAppMenuExtras(tile: Tile, power: PowerSetup, kids: Boolean): AppMenuExtras {
    val context = LocalContext.current
    val iconPx = with(LocalDensity.current) { ShortcutIcon.roundToPx() }
    val app = tile.id.startsWith("app:")
    val first = remember(tile.id) {
        val never = NeverStopped.known
        val pkg = tile.id.removePrefix("app:")
        val stop = app && never != null && canForceStop(pkg, power.status.value is PowerStatus.Ready, kids) { never }
        AppMenuExtras(forceStop = if (stop) power.forceStop(pkg, tile.title) else null)
    }
    return produceState(first, tile.id) {
        if (app) value = withContext(Dispatchers.IO) { readAppMenuExtras(context, power, tile, kids, iconPx) }
    }.value
}

private suspend fun readAppMenuExtras(context: Context, power: PowerSetup, tile: Tile, kids: Boolean, iconPx: Int): AppMenuExtras {
    val pkg = tile.id.removePrefix("app:")
    val stoppable = canForceStop(pkg, !kids && powerReady(power), kids) { NeverStopped.read(context) }
    val shortcuts = runCatching { readShortcuts(context, pkg, iconPx) }
        .onFailure { android.util.Log.w("Lounge", "shortcuts of $pkg: ${it.message}") }
        .getOrDefault(emptyList())
    return AppMenuExtras(if (stoppable) power.forceStop(pkg, tile.title) else null, shortcuts)
}

/**
 * Whether Power Setup can run a command now. Its status is read only at start and from its own
 * sheets, so where it was set up before and is not known to be ready, it is checked first.
 */
private suspend fun powerReady(power: PowerSetup): Boolean =
    power.status.value is PowerStatus.Ready ||
        ((power.hasKey || power.shizukuInstalled) && runCatching { power.refresh() }.getOrNull() is PowerStatus.Ready)

/** The app's shortcuts a menu lists, with pictures [iconPx] square. Nothing unless Lounge is the TV's home screen. */
internal fun readShortcuts(context: Context, packageName: String, iconPx: Int): List<AppShortcut> {
    val apps = context.getSystemService(LauncherApps::class.java) ?: return emptyList()
    // Android shows an app's shortcuts only to the TV's home screen.
    if (!apps.hasShortcutHostPermission()) return emptyList()
    val query = LauncherApps.ShortcutQuery()
        .setPackage(packageName)
        .setQueryFlags(LauncherApps.ShortcutQuery.FLAG_MATCH_MANIFEST or LauncherApps.ShortcutQuery.FLAG_MATCH_DYNAMIC)
    val found = apps.getShortcuts(query, Process.myUserHandle()).orEmpty().associateBy { it.id }
    val density = context.resources.displayMetrics.densityDpi
    return shortcutsShown(found.values.map { it.asShortcut() }).map { shortcut ->
        val icon = runCatching { apps.getShortcutIconDrawable(found.getValue(shortcut.id), density) }.getOrNull()
            ?: runCatching { context.packageManager.getApplicationIcon(packageName) }.getOrNull()
        shortcut.copy(icon = icon?.let { runCatching { it.toBitmap(iconPx, iconPx).asImageBitmap() }.getOrNull() })
    }
}

private fun ShortcutInfo.asShortcut() = AppShortcut(
    packageName = `package`,
    id = id,
    label = (shortLabel?.takeIf { it.isNotBlank() } ?: longLabel)?.toString().orEmpty(),
    declared = isDeclaredInManifest,
    rank = rank,
    enabled = isEnabled,
)

/** Opens [shortcut] as its app asks; false when Android would not. */
internal fun startShortcut(context: Context, shortcut: AppShortcut): Boolean = runCatching {
    context.getSystemService(LauncherApps::class.java).startShortcut(shortcut.packageName, shortcut.id, null, null, Process.myUserHandle())
}.onFailure { android.util.Log.w("Lounge", "shortcut ${shortcut.id} of ${shortcut.packageName}: ${it.message}") }.isSuccess

/** Stops an app through Power Setup, to the end even if the menu has gone, and returns what to say of it. */
internal suspend fun forceStop(power: PowerSetup, action: PowerAction, resources: Resources, title: String): String = try {
    val result = power.finish { power.run(action) }
    if (result.ok) resources.getString(R.string.tile_menu_force_stopped, title) else PowerSetup.failureSentence(resources, result.output)
} catch (e: PrivilegedException) {
    e.message ?: resources.getString(R.string.power_control_didnt_work)
}
