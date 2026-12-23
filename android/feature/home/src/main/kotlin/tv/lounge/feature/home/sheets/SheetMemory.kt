package tv.lounge.feature.home.sheets

import android.os.SystemClock
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import tv.lounge.core.AskStatus
import tv.lounge.core.ChannelInfo
import tv.lounge.core.GroupInfo
import tv.lounge.core.ItemRef
import tv.lounge.core.PluginInfo
import tv.lounge.core.RowInfo
import tv.lounge.core.SourceInfo
import tv.lounge.feature.home.screensaver.ShaderStyle
import tv.lounge.feature.home.tv.AccessoryBattery

/**
 * What the sheets last read, kept while Lounge runs. A sheet opens on it at once and reads again
 * behind it. Settings counts from the same lists the other sheets show and change, so the two
 * agree on the way back. Null is what has not been read yet.
 */
@Stable
internal class SheetMemory {
    var plugins: List<PluginInfo>? by mutableStateOf(null)
    var askStatus: AskStatus? by mutableStateOf(null)
    var tellsHome: Boolean? by mutableStateOf(null)
    var channels: List<ChannelInfo>? by mutableStateOf(null)
    var groups: List<GroupInfo>? by mutableStateOf(null)
    var rows: List<RowInfo>? by mutableStateOf(null)
    var hiddenItems: List<ItemRef>? by mutableStateOf(null)
    var sources: List<SourceInfo>? by mutableStateOf(null)
    var recentApps: Int? by mutableStateOf(null)
    var appsOnly: Boolean? by mutableStateOf(null)
    /** The live backgrounds, without their programs. */
    var scenes: List<ShaderStyle>? by mutableStateOf(null)
    var batteries: List<AccessoryBattery>? by mutableStateOf(null)

    private var edits = 0
    private var editedAt = Long.MIN_VALUE / 2

    /** Notes a change shown here at once and sent to the core, which takes it up a moment later. */
    fun edited() {
        edits++
        editedAt = SystemClock.uptimeMillis()
    }

    /** What [read] finds off the main thread, once every change noted here has had its turn in the core. */
    suspend fun <T> settled(read: () -> T): T {
        while (true) {
            delay(editedAt + EDIT_SETTLES_MS - SystemClock.uptimeMillis())
            val began = edits
            val found = withContext(Dispatchers.IO) { read() }
            if (edits == began) return found
        }
    }

    private companion object {
        /** How long the core is given to take up a change. */
        const val EDIT_SETTLES_MS = 400L
    }
}
