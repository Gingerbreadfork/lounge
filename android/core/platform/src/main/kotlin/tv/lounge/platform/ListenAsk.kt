package tv.lounge.platform

import java.util.concurrent.atomic.AtomicLong

/**
 * Goes beside the intent that has Lounge listen. Android gives a screen it rebuilds its old intent
 * again, and other apps can send one too, so the intent alone opens no microphone.
 */
object ListenAsk {
    private const val LASTS_MS = 30_000L
    private const val NONE = Long.MIN_VALUE
    private val askedAt = AtomicLong(NONE)

    /** Notes at [now], in elapsed time, that a remote button asked Lounge to listen. */
    fun note(now: Long) = askedAt.set(now)

    /** Takes up the asking, once: whether there was one, and a moment ago. */
    fun take(now: Long): Boolean {
        val at = askedAt.getAndSet(NONE)
        return at != NONE && now - at in 0..LASTS_MS
    }
}
