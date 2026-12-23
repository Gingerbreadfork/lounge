package tv.lounge.feature.home.screensaver

import android.content.Context
import android.graphics.BitmapShader
import android.graphics.RuntimeShader
import android.graphics.Shader
import android.os.Build
import androidx.annotation.RequiresApi
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.viewinterop.AndroidView
import tv.lounge.design.BlueNoise
import tv.lounge.design.LoungeTheme
import tv.lounge.platform.PanelSize
import tv.lounge.feature.home.about.shown
import tv.lounge.feature.home.screensaver.flat.FlatRenderer
import tv.lounge.feature.home.screensaver.flat.dim
import tv.lounge.feature.home.screensaver.flat.flat
import tv.lounge.feature.home.screensaver.flat.flatView

// Lounge's finishing pass, drawn over every scene at the size of the surface's buffer: the room's
// vignette, the house lights, a ceiling on highlights so nothing glares at night, and one level of
// blue noise a pixel against banding.
private const val FINISH_SKSL = """
uniform shader scene;
uniform shader blue;
uniform float2 resolution;
uniform float brightness;

half4 main(float2 coord) {
    half3 c = saturate(scene.eval(coord).rgb);
    float2 v = coord / resolution - 0.5;
    v.x *= resolution.x / resolution.y;
    c *= half(brightness * (1.0 - 0.32 * smoothstep(0.55, 1.1, length(v))));
    half m = max(c.r, max(c.g, c.b));
    if (m > 0.72) {
        c *= (0.72 + (m - 0.72) * 0.45) / m;
    }
    c += blue.eval(coord).r;
    return half4(c, 1.0);
}
"""

/** How long a scene takes to come up out of black, or to go back into it. */
internal const val SCENE_FADE_MS = 1_200

/**
 * A scene as the screensaver, drawn behind the clock and its name. It comes
 * up out of black once its first frame is there and goes back down into it while [leaving], and
 * the house lights are the [room]'s.
 */
@Composable
internal fun ShaderScreensaver(style: ShaderStyle, room: AmbientRoom, onUnusable: (String) -> Unit, preview: Boolean = false, leaving: Boolean = false) {
    val motion = LoungeTheme.motion
    var shown by remember(style) { mutableStateOf(false) }
    val cover = animateFloatAsState(if (shown && !leaving) 0f else 1f, tween(if (motion.reducedMotion) 0 else SCENE_FADE_MS), label = "sceneCover")
    // Whatever went wrong last time, this run decides afresh.
    LaunchedEffect(style) { SceneMemory.seen.remove(style.id) }
    Box(Modifier.fillMaxSize().background(Color.Black)) {
        if (style.flat || Build.VERSION.SDK_INT >= 33) {
            if (style.flat) {
                FlatSurface(style, room.lights, motion.reducedMotion, onUnusable, onShown = { shown = true })
            } else if (Build.VERSION.SDK_INT >= 33) {
                SaverSurface(style, room.lights, motion.reducedMotion, preview, onUnusable, onShown = { shown = true })
            }
            // The surface is behind the window, so black drawn here covers it until it has a frame.
            Box(Modifier.fillMaxSize().drawBehind { if (cover.value > 0.001f) drawRect(Color.Black, alpha = cover.value) })
        } else {
            LaunchedEffect(Unit) { onUnusable("abstract screensavers need Android 13") }
        }
        AmbientCaption(room, style.nameIn(LocalResources.current), style.origin)
    }
}

/** A flat scene under the house lights. */
@Composable
private fun FlatSurface(style: ShaderStyle, lights: State<Float>, slow: Boolean, onUnusable: (String) -> Unit, onShown: () -> Unit) {
    val colors = LoungeTheme.colors
    val renderer = remember(style, colors, slow) {
        FlatRenderer(style.id, colors.flat(), if (slow) 0.35f else 1f, light = { canvas, _, _ -> dim(canvas, lights.value) }, onFailed = onUnusable, onShown = onShown)
    }
    key(renderer) {
        AndroidView(factory = { c: Context -> flatView(c, renderer).apply { setZOrderMediaOverlay(true) } }, modifier = Modifier.fillMaxSize())
    }
    DisposableEffect(renderer) { onDispose { renderer.close() } }
}

@RequiresApi(33)
@Composable
private fun SaverSurface(style: ShaderStyle, lights: State<Float>, slow: Boolean, preview: Boolean, onUnusable: (String) -> Unit, onShown: () -> Unit) {
    val context = LocalContext.current
    val colors = LoungeTheme.colors
    val panel = remember { PanelSize.of(context) }
    // Each renderer has a finish of its own: one is still drawing as the next starts.
    val finish = remember(style, colors, slow, preview) { SaverFinish() }
    val renderer = remember(finish) {
        SceneRenderer(
            context,
            style,
            colors,
            finish,
            ladderFor = { w, h -> SceneLadder.saver(w, h, panel, style.fine) },
            preview = preview,
            speed = if (slow) 0.35f else 1f,
            onUnusable = onUnusable,
            onShown = onShown,
        )
    }
    LaunchedEffect(finish) { snapshotFlow { lights.value }.collect { finish.brightness = it } }
    // A new scene gets a new surface: the callbacks that start a renderer fire once per surface.
    key(renderer) {
        AndroidView(
            factory = { c: Context ->
                // Over a live background's surface, still under the window.
                sceneView(c, renderer).apply { setZOrderMediaOverlay(true) }
            },
            modifier = Modifier.fillMaxSize(),
        )
    }
    DisposableEffect(renderer) { onDispose { renderer.close() } }
}

@RequiresApi(33)
private class SaverFinish : SceneFinish {
    @Volatile var brightness: Float = 1f
    override val shader = made()
    override val detailShader = made()

    private fun made() = RuntimeShader(FINISH_SKSL).apply {
        setInputShader("blue", BitmapShader(BlueNoise.bitmap, Shader.TileMode.REPEAT, Shader.TileMode.REPEAT))
    }

    override fun prepare(target: RuntimeShader, width: Float, height: Float, scale: Float): Boolean {
        target.setFloatUniform("resolution", width, height)
        target.setFloatUniform("brightness", brightness)
        return true
    }
}
