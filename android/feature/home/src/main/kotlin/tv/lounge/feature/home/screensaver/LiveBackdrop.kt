package tv.lounge.feature.home.screensaver

import android.content.Context
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.RuntimeShader
import android.graphics.Shader
import androidx.annotation.RequiresApi
import androidx.compose.animation.Animatable
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.VectorConverter
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.LocalLifecycleOwner
import kotlinx.coroutines.flow.collectLatest
import tv.lounge.design.BlueNoise
import tv.lounge.design.Dimens
import tv.lounge.design.FollowLight
import tv.lounge.design.LightState
import tv.lounge.design.LoungeTheme
import tv.lounge.design.rememberIdleLevel
import tv.lounge.feature.home.screensaver.flat.FlatRenderer
import tv.lounge.feature.home.screensaver.flat.Pool
import tv.lounge.feature.home.screensaver.flat.dim
import tv.lounge.feature.home.screensaver.flat.flat
import tv.lounge.feature.home.screensaver.flat.flatView

// The room's light over a live scene, drawn with it at the scene's own size: the scene clamped as a
// buffer would hold it, dimmed and held under a ceiling so the tiles stay the brightest things in
// the room, the focused tile's spill and the playbill's light as the still field draws them, and
// one level of blue noise a pixel against banding. The compositor scales the result to the screen.
private const val LIVE_FINISH_SKSL = """
uniform shader scene;
uniform shader blue;
uniform float level;
uniform float2 spill;
uniform float spillR;
uniform float spillAlpha;
layout(color) uniform half4 spillColor;
uniform float2 bill;
uniform float2 billRadii;
uniform float billAlpha;
layout(color) uniform half4 billColor;

half4 main(float2 frag) {
    half3 c = saturate(scene.eval(frag).rgb) * half(level);
    half m = max(c.r, max(c.g, c.b));
    if (m > 0.5) {
        c *= (0.5 + (m - 0.5) * 0.3) / m;
    }
    float ds = length(frag - spill) / spillR;
    float s = pow(clamp(1.0 - ds / 0.7, 0.0, 1.0), 1.8) * spillAlpha;
    c = mix(c, spillColor.rgb, half(s));
    float2 e = (frag - bill) / billRadii;
    float bl = pow(clamp(1.0 - length(e), 0.0, 1.0), 1.6) * billAlpha;
    c = mix(c, billColor.rgb, half(bl));
    c += blue.eval(frag).r;
    return half4(c, 1.0);
}
"""

/** The lights for one frame, in window pixels. */
private class Lights(
    val level: Float,
    val spill: Offset,
    val spillRadius: Float,
    val spillAlpha: Float,
    val spillColor: Color,
    val bill: Offset?,
    val billRadii: Offset,
    val billAlpha: Float,
    val billColor: Color,
    val windowWidth: Float,
)

/** Follows the home's lights, giving [onLights] each change; it starts over for a new [target]. */
@Composable
private fun RoomLights(state: LightState, target: Any, onLights: (Lights) -> Unit) {
    val colors = LoungeTheme.colors
    val motion = LoungeTheme.motion
    val density = LocalDensity.current
    DisposableEffect(state) {
        state.fieldDrawsLights = true
        onDispose { state.fieldDrawsLights = false }
    }
    // The spill moves with focus over `travel` and takes the tile's colour over `curtain`, as the
    // still field's does; the first light is placed, not swept into.
    val spillCenter = remember { Animatable(Offset(960f, 540f), Offset.VectorConverter) }
    val spillColor = remember { Animatable(colors.houselight) }
    FollowLight(state, spillCenter, motion)
    LaunchedEffect(motion.reducedMotion) {
        var placed = false
        snapshotFlow { state.color }.collectLatest { target ->
            if (motion.reducedMotion || !placed) spillColor.snapTo(target) else spillColor.animateTo(target, motion.curtain())
            placed = true
        }
    }
    val idleLevel = rememberIdleLevel(state.idle)
    val activeLevel = animateFloatAsState(if (state.active) 1f else 0f, if (state.active) motion.snap() else motion.settle(), label = "liveSpillActive")
    val spillAlpha = if (LoungeTheme.visuals.spill) 0.20f * colors.spillScale else 0f
    val billAlpha = 0.22f * colors.spillScale
    val windowWidth = LocalResources.current.displayMetrics.widthPixels.toFloat()
    val spillRadius = with(density) { Dimens.spillRadius.toPx() }

    LaunchedEffect(target, spillAlpha, billAlpha) {
        snapshotFlow {
            val level = idleLevel.value * state.warmth
            val bill = state.bill
            Lights(
                level = 0.72f * (0.6f + 0.4f * level),
                spill = spillCenter.value,
                spillRadius = spillRadius,
                spillAlpha = spillAlpha * level * activeLevel.value,
                spillColor = spillColor.value,
                bill = bill?.center,
                billRadii = if (bill != null) Offset(bill.rx, bill.ry) else Offset(1f, 1f),
                billAlpha = if (bill != null) billAlpha * level * bill.strength().coerceIn(0f, 1f) else 0f,
                billColor = bill?.color ?: Color.Black,
                windowWidth = windowWidth,
            )
        }.collect { onLights(it) }
    }
}

/**
 * A live background: one of the abstract scenes behind the room instead of the still light
 * field, with the same lights over it. It is drawn on a surface of its own behind the window, so
 * the home itself does not redraw for it; it freezes with the field's clock, after a minute without
 * input or under an opaque overlay, and while the home is not in front, and gives way to the still
 * field when it is too heavy.
 */
@RequiresApi(33)
@Composable
fun LiveBackdrop(style: ShaderStyle, state: LightState, onUnusable: (String) -> Unit, modifier: Modifier = Modifier) {
    val colors = LoungeTheme.colors
    val context = LocalContext.current
    // Each renderer has a finish of its own: one is still drawing as the next starts.
    val finish = remember(style, colors) { LiveFinish() }
    val renderer = remember(finish) {
        SceneRenderer(context, style, colors, finish, { w, h -> SceneLadder.live(w, h) }, preview = false, speed = 1f, onUnusable = onUnusable)
    }
    RoomLights(state, finish) { finish.lights = it }
    RestWithTheHome(state, renderer) { renderer.paused = it }
    // A new scene gets a new surface: the callbacks that start a renderer fire once per surface.
    key(renderer) {
        AndroidView(
            factory = { c: Context -> sceneView(c, renderer) },
            modifier = modifier.fillMaxSize(),
        )
    }
    DisposableEffect(renderer) { onDispose { renderer.close() } }
}

/**
 * Rests the scene of [renderer] with the field's clock, and while the home is not in front, so
 * that no frame is on its way to the surface by the time the home is stopped.
 */
@Composable
internal fun RestWithTheHome(state: LightState, renderer: Any, rest: (Boolean) -> Unit) {
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    var inFront by remember { mutableStateOf(lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) }
    // Said here too: a pause and a resume in one turn of the main thread leave the flow nothing to tell.
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) {
        inFront = true
        rest(state.paused)
    }
    LifecycleEventEffect(Lifecycle.Event.ON_PAUSE) {
        inFront = false
        rest(true)
    }
    LaunchedEffect(renderer) { snapshotFlow { state.paused || !inFront }.collect { rest(it) } }
}

/** A flat scene as the live background, with the same lights over it; see [LiveBackdrop]. */
@Composable
internal fun FlatBackdrop(style: ShaderStyle, state: LightState, onUnusable: (String) -> Unit, modifier: Modifier = Modifier) {
    val colors = LoungeTheme.colors
    val light = remember(style, colors) { FlatLight() }
    val renderer = remember(light) { FlatRenderer(style.id, colors.flat(), speed = 1f, light = light::draw, onFailed = onUnusable) }
    RoomLights(state, light) { light.lights = it }
    RestWithTheHome(state, renderer) { renderer.paused = it }
    key(renderer) {
        AndroidView(factory = { c: Context -> flatView(c, renderer) }, modifier = modifier.fillMaxSize())
    }
    DisposableEffect(renderer) { onDispose { renderer.close() } }
}

/** The room's light over a flat scene, drawn as plain shapes. */
private class FlatLight {
    @Volatile var lights: Lights? = null
    private val spill = Pool(reach = 0.7f, falloff = 1.8f)
    private val bill = Pool(reach = 1f, falloff = 1.6f)

    fun draw(canvas: Canvas, width: Int, height: Int) {
        val l = lights
        // Lower than a shaded scene, whose brightest parts are held down on their own.
        dim(canvas, 0.8f * (l?.level ?: 0.5f))
        if (l == null) return
        // The lights are placed in the window's pixels, 16 to 9 like the frame.
        val k = width / l.windowWidth
        spill.draw(canvas, l.spill.x * k, l.spill.y * k, l.spillRadius * k, l.spillRadius * k, l.spillColor.toArgb(), l.spillAlpha)
        val at = l.bill ?: return
        bill.draw(canvas, at.x * k, at.y * k, l.billRadii.x * k, l.billRadii.y * k, l.billColor.toArgb(), l.billAlpha)
    }
}

/** The live background's finish: the lights of the frame being drawn, in the buffer's own pixels. */
@RequiresApi(33)
private class LiveFinish : SceneFinish {
    @Volatile var lights: Lights? = null
    override val shader = made()
    override val detailShader = made()

    private fun made() = RuntimeShader(LIVE_FINISH_SKSL).apply {
        setInputShader("blue", BitmapShader(BlueNoise.bitmap, Shader.TileMode.REPEAT, Shader.TileMode.REPEAT))
    }

    private var applied: Lights? = null
    private var appliedTo: RuntimeShader? = null
    private var appliedScale = 0f

    override fun prepare(target: RuntimeShader, width: Float, height: Float, scale: Float): Boolean {
        val l = lights ?: return false
        val k = scale
        if (l === applied && target === appliedTo && k == appliedScale) return true
        applied = l
        appliedTo = target
        appliedScale = k
        target.setFloatUniform("level", l.level)
        target.setFloatUniform("spill", l.spill.x * k, l.spill.y * k)
        target.setFloatUniform("spillR", l.spillRadius * k)
        target.setFloatUniform("spillAlpha", l.spillAlpha)
        target.setColorUniform("spillColor", android.graphics.Color.valueOf(l.spillColor.red, l.spillColor.green, l.spillColor.blue, 1f))
        val bill = l.bill
        if (bill != null) {
            target.setFloatUniform("bill", bill.x * k, bill.y * k)
            target.setFloatUniform("billRadii", (l.billRadii.x * k).coerceAtLeast(1f), (l.billRadii.y * k).coerceAtLeast(1f))
            target.setFloatUniform("billAlpha", l.billAlpha)
            target.setColorUniform("billColor", android.graphics.Color.valueOf(l.billColor.red, l.billColor.green, l.billColor.blue, 1f))
        } else {
            target.setFloatUniform("bill", -10000f, -10000f)
            target.setFloatUniform("billRadii", 1f, 1f)
            target.setFloatUniform("billAlpha", 0f)
            target.setColorUniform("billColor", android.graphics.Color.valueOf(0f, 0f, 0f, 1f))
        }
        return true
    }
}
