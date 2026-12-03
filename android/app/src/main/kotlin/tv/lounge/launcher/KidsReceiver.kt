package tv.lounge.launcher

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

/**
 * Ends Kids mode for a parent at a computer who has lost the code and has no paired phone. The
 * manifest lets only the shell send this, which is out of a child's reach.
 */
class KidsReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != ACTION_END) return
        val app = context.applicationContext as? LoungeApplication ?: return
        val pending = goAsync()
        Thread({
            try {
                app.awaitCoreOrNull()?.endKids()
                pending.resultData = "Kids mode is off"
            } finally {
                pending.finish()
            }
        }, "kids-end").start()
    }

    companion object {
        const val ACTION_END = "tv.lounge.launcher.END_KIDS_MODE"
    }
}
