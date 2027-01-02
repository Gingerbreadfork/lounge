package tv.lounge.design

import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFontFamilyResolver
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.tv.material3.LocalContentColor
import androidx.tv.material3.LocalTextStyle

enum class LoungeThemeVariant { Dusk, House, Hearth, Opera, Marquee, GreenRoom, Moonlight, Graphite, Cabaret, Aquarium, Absinthe, Ultraviolet, Blackout, HighContrast }

fun LoungeThemeVariant.colors(): LoungeColors = when (this) {
    LoungeThemeVariant.Dusk -> LoungeColors.Dusk
    LoungeThemeVariant.House -> LoungeColors.House
    LoungeThemeVariant.Hearth -> LoungeColors.Hearth
    LoungeThemeVariant.Opera -> LoungeColors.Opera
    LoungeThemeVariant.Marquee -> LoungeColors.Marquee
    LoungeThemeVariant.GreenRoom -> LoungeColors.GreenRoom
    LoungeThemeVariant.Moonlight -> LoungeColors.Moonlight
    LoungeThemeVariant.Graphite -> LoungeColors.Graphite
    LoungeThemeVariant.Cabaret -> LoungeColors.Cabaret
    LoungeThemeVariant.Aquarium -> LoungeColors.Aquarium
    LoungeThemeVariant.Absinthe -> LoungeColors.Absinthe
    LoungeThemeVariant.Ultraviolet -> LoungeColors.Ultraviolet
    LoungeThemeVariant.Blackout -> LoungeColors.Blackout
    LoungeThemeVariant.HighContrast -> LoungeColors.HighContrast
}

/** Per-tier visual budget (DESIGN.md §12). Lite holds what Lite mode leaves out unless the person keeps it. */
@Immutable
data class LoungeVisuals(
    /** Whether the light behind the focused tile is drawn, over whatever is behind the home. */
    val spill: Boolean,
    /** How strongly a focused tile glows. */
    val glowAlpha: Float,
    /** Whether the moving light behind the home, and the live backgrounds drawn with it, are on. */
    val shaderWallpaper: Boolean,
    /** A Tier A TV, with room for the faster light clock, more prefetching and a smoother push-in. */
    val tierA: Boolean = false,
    /** Whether the Now Playing bars move. Each step costs the TV a frame, which a slow one feels. */
    val movingBars: Boolean = true,
    /** Whether every row of the home is built ahead in idle time, or only the rows beside those on screen. */
    val everyRowAhead: Boolean = true,
    /** Whether a picture fades in as it arrives, or shows at once. */
    val pictureFadeIn: Boolean = true,
    /** Whether the Stage's picture crossfades to the next selection, or cuts. */
    val stageCrossfade: Boolean = true,
    /** Whether the screensaver's pictures push in and crossfade slowly, or hold still and give way in a short fade. */
    val screensaverMotion: Boolean = true,
    /** How many megabytes of decoded pictures are kept in memory for when they are shown again. */
    val pictureCacheMb: Int = 40,
    /** Whether Lite mode is on, by hand or because the TV is small, whatever the person has kept. */
    val lite: Boolean = false,
) {
    companion object {
        val TierA = LoungeVisuals(spill = true, glowAlpha = 0.34f, shaderWallpaper = true, tierA = true, pictureCacheMb = 40)
        val TierB = LoungeVisuals(spill = true, glowAlpha = 0.34f, shaderWallpaper = true, pictureCacheMb = 28)
        val Lite = LoungeVisuals(
            spill = false,
            glowAlpha = 0.34f,
            shaderWallpaper = false,
            movingBars = false,
            everyRowAhead = false,
            pictureFadeIn = false,
            stageCrossfade = false,
            screensaverMotion = false,
            pictureCacheMb = 14,
            lite = true,
        )
    }
}

val LocalLoungeVisuals = staticCompositionLocalOf { LoungeVisuals.TierA }

/** Layout constants at 1080p (DESIGN.md §5). */
object Dimens {
    val safeX: Dp = 96.dp
    val safeY: Dp = 54.dp
    val topBarHeight: Dp = 48.dp
    val gutter: Dp = 24.dp
    val rowGap: Dp = 32.dp
    /** A 40 px header line plus 18 px of clear air, so a focused tile lifts into space, not type. */
    val rowHeaderHeight: Dp = 58.dp
    /** Light room every focusable container reserves on each side; light is never clipped. */
    val glowRoom: Dp = 56.dp
    val tileRadius: Dp = 12.dp
    val stageRadius: Dp = 20.dp
    val sheetWidth: Dp = 640.dp
    val stageArtworkWidth: Dp = 1120.dp
    val stageArtworkHeight: Dp = 630.dp
    val playbillWidth: Dp = 560.dp
    val collapsedStageHeight: Dp = 200.dp
    val stripTileWidth: Dp = 232.dp
    val stripTileHeight: Dp = 130.dp
    val glowRadius: Dp = 32.dp
    val spillRadius: Dp = 1100.dp
}

object LoungeTheme {
    val colors: LoungeColors
        @Composable get() = LocalLoungeColors.current
    val typography: LoungeTypography
        @Composable get() = LocalLoungeTypography.current
    val motion: LoungeMotion
        @Composable get() = LocalLoungeMotion.current
    val visuals: LoungeVisuals
        @Composable get() = LocalLoungeVisuals.current
    val textScale: Float
        @Composable get() = LocalTextScale.current
}

@Composable
fun LoungeTheme(
    variant: LoungeThemeVariant = LoungeThemeVariant.Dusk,
    reducedMotion: Boolean = false,
    visuals: LoungeVisuals = LoungeVisuals.TierA,
    /** How much larger than designed the words are drawn, as Settings has it. */
    textScale: Float = 1f,
    /** Whether the theme's `velvet` lies behind [content]. A panel drawn over another app goes without it. */
    filled: Boolean = true,
    /** The colours of a theme of the person's own, in place of the [variant]'s. */
    own: LoungeColors? = null,
    content: @Composable () -> Unit,
) {
    val colors = own ?: variant.colors()
    val lit = if (colors.focusRing) visuals.copy(glowAlpha = (visuals.glowAlpha * 2f).coerceAtMost(1f)) else visuals
    val motion = if (reducedMotion) LoungeMotion.Reduced else LoungeMotion.Default
    val designDensity = designDensity()
    // The type scale carries the growth itself. Through the density, Compose would leave large type almost as it is.
    val systemScale = LocalConfiguration.current.fontScale
    val scale = (systemScale * textScale).coerceAtMost(maxOf(systemScale, MAX_TEXT_SCALE))
    val type = remember(colors.focusRing, scale) { (if (colors.focusRing) LoungeTypography.Bold else LoungeTypography.Default).scaled(scale) }
    // Read through the configuration, so turning bold text on or off reaches the text at once.
    val configuration = LocalConfiguration.current
    val context = LocalContext.current
    val fontResolver = remember(configuration) { LoungeFonts.resolver(context) }
    CompositionLocalProvider(
        LocalDensity provides designDensity,
        LocalFontFamilyResolver provides fontResolver,
        LocalLoungeColors provides colors,
        LocalLoungeTypography provides type,
        LocalTextScale provides scale,
        LocalLoungeMotion provides motion,
        LocalLoungeVisuals provides lit,
        LocalContentColor provides colors.limelight,
        LocalTextStyle provides type.body,
        LocalIndication provides NoIndication,
    ) {
        // The velvet fill stays even under the light field: the field is a scaled offscreen layer,
        // and without an opaque fill beneath it the GPU leaves last frame's pixels where nothing drew.
        Box(if (filled) Modifier.fillMaxSize().background(colors.velvet) else Modifier.fillMaxSize()) { content() }
    }
}

/** The largest font scale the layouts keep whole (DESIGN.md §4.1). */
private const val MAX_TEXT_SCALE = 1.3f

/**
 * Every number in DESIGN.md is a pixel on a 1920-wide canvas. This density makes one design pixel
 * one physical pixel at 1080p and two at 4K. Its font scale is 1: the type scale grows instead.
 */
@Composable
private fun designDensity(): Density {
    val system = LocalDensity.current
    val widthPx = LocalWindowInfo.current.containerSize.width
    val scale = if (widthPx > 0) widthPx / 1920f else system.density / 2f
    return Density(density = scale, fontScale = 1f)
}

/** Reads the system's reduced-motion preference (animator duration scale of 0). */
@Composable
fun systemReducedMotion(): Boolean {
    val context = LocalContext.current
    val scale = android.provider.Settings.Global.getFloat(
        context.contentResolver,
        android.provider.Settings.Global.ANIMATOR_DURATION_SCALE,
        1f,
    )
    return scale == 0f
}

/** Focus is expressed by light, never by Material ripples or rings. */
private object NoIndication : androidx.compose.foundation.IndicationNodeFactory {
    override fun create(interactionSource: androidx.compose.foundation.interaction.InteractionSource): androidx.compose.ui.Modifier.Node =
        object : androidx.compose.ui.Modifier.Node() {}

    override fun equals(other: Any?): Boolean = other === this
    override fun hashCode(): Int = -1
}

