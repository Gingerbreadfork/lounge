package tv.lounge.feature.home.screensaver.flat

import androidx.compose.ui.graphics.toArgb
import tv.lounge.design.LoungeColors

/** Lounge's flat scenes by the name in their id, in the order they are listed. */
internal object FlatScenes {
    private val all: Map<String, (FlatColors, Int, Int) -> FlatScene> = linkedMapOf(
        "theatre" to ::ToyTheatre,
        "koi" to ::Koi,
        "deco" to ::Deco,
        "train" to ::NightTrain,
        "bounce" to ::Bounce,
    )
    val ids: List<String> = all.keys.map { "lounge:$it" }

    fun make(id: String, colors: FlatColors, width: Int, height: Int): FlatScene? = all[id.removePrefix("lounge:")]?.invoke(colors, width, height)
}

internal fun LoungeColors.flat() = FlatColors(velvet.toArgb(), horizon.toArgb(), curtain.toArgb(), houselight.toArgb(), ember.toArgb(), signal.toArgb(), dust.toArgb())
