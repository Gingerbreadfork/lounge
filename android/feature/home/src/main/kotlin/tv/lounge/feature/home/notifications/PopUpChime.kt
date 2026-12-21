package tv.lounge.feature.home.notifications

import android.content.Context
import android.media.AudioAttributes
import android.media.SoundPool
import android.os.Handler
import android.os.Looper

/**
 * Plays a pop-up's chime wherever the pop-up shows, with or without Lounge's own screen. Made on
 * first use and let go a minute after the last chime. Used on the main thread only.
 */
internal class PopUpChime(private val context: Context) {
    private val main = Handler(Looper.getMainLooper())
    private var pool: SoundPool? = null
    private var id = 0
    private var loaded = false
    private var waiting = 0f
    private val letGo = Runnable {
        pool?.release()
        pool = null
        loaded = false
        waiting = 0f
    }

    fun play(volume: Float) {
        main.removeCallbacks(letGo)
        val ready = pool ?: open()
        if (loaded) ready.play(id, volume, volume, 1, 0, 1f) else waiting = volume
        main.postDelayed(letGo, KEEP_MS)
    }

    // The usage of Lounge's other sounds, which Android routes with the film, so the chime leaves
    // by the same output, a soundbar or receiver included.
    private fun open(): SoundPool {
        val made = SoundPool.Builder()
            .setMaxStreams(1)
            .setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_ASSISTANCE_SONIFICATION)
                    .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                    .build(),
            )
            .build()
        made.setOnLoadCompleteListener { p, loadedId, status ->
            if (loadedId != id || status != 0) return@setOnLoadCompleteListener
            loaded = true
            if (waiting > 0f) p.play(id, waiting, waiting, 1, 0, 1f)
            waiting = 0f
        }
        id = made.load(context, tv.lounge.design.R.raw.ui_chime, 1)
        pool = made
        return made
    }

    private companion object {
        const val KEEP_MS = 60_000L
    }
}
