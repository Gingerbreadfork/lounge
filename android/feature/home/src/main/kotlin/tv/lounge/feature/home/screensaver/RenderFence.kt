package tv.lounge.feature.home.screensaver

import android.graphics.Bitmap
import android.graphics.HardwareRenderer
import android.os.Build
import androidx.annotation.RequiresApi

/**
 * Waits for the frames already handed to the render thread. A frame posted to a surface is still
 * being drawn after unlockCanvasAndPost returns, and Android disconnects a SurfaceView's surface
 * as surfaceDestroyed returns. A frame swapped after that ends the process on some GPUs.
 */
internal object RenderFence {
    @RequiresApi(29)
    private object Own {
        val renderer = HardwareRenderer()
    }

    /** Call it in surfaceDestroyed, once nothing more can be posted to the surface. */
    fun await() {
        runCatching {
            // Each of these is run by the render thread in its turn and waited for here.
            if (Build.VERSION.SDK_INT >= 29) {
                Own.renderer.stop()
            } else {
                Bitmap.createBitmap(1, 1, Bitmap.Config.ARGB_8888).copy(Bitmap.Config.HARDWARE, false)?.recycle()
            }
        }
    }
}
