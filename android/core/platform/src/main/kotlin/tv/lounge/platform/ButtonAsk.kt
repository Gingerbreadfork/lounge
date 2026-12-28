package tv.lounge.platform

import java.util.concurrent.atomic.AtomicLong

/**
 * Goes beside an intent that has Lounge do a remote button's job. Android gives a screen it
 * rebuilds its old intent again, and other apps can send one too, so the intent alone does nothing.
 */
open class ButtonAsk {
    private val askedAt = AtomicLong(NONE)

    /** Notes at [now], in elapsed time, that a remote button asked. */
    fun note(now: Long) = askedAt.set(now)

    /** Takes up the asking, once: whether there was one, and a moment ago. */
    fun take(now: Long): Boolean {
        val at = askedAt.getAndSet(NONE)
        return at != NONE && now - at in 0..LASTS_MS
    }

    private companion object {
        const val LASTS_MS = 30_000L
        const val NONE = Long.MIN_VALUE
    }
}

/** A remote button asked Lounge to listen. */
object ListenAsk : ButtonAsk()

/** A remote button asked for the screen of all apps. */
object AllAppsAsk : ButtonAsk()
