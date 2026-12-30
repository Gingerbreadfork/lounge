package tv.lounge.feature.home.settings

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathBuilder
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.unit.dp

/** Glyphs for settings rows whose meaning `LoungeIcons` has none for, drawn the same way. */
internal object SettingsGlyphs {
    private fun icon(name: String, builder: ImageVector.Builder.() -> Unit): ImageVector =
        ImageVector.Builder(name = name, defaultWidth = 28.dp, defaultHeight = 28.dp, viewportWidth = 28f, viewportHeight = 28f)
            .apply(builder)
            .build()

    private fun ImageVector.Builder.stroke(d: PathBuilder.() -> Unit) {
        path(
            fill = null,
            stroke = SolidColor(Color.White),
            strokeLineWidth = 2.2f,
            strokeLineCap = StrokeCap.Round,
            strokeLineJoin = StrokeJoin.Round,
            pathFillType = PathFillType.NonZero,
            pathBuilder = d,
        )
    }

    private fun ImageVector.Builder.fill(d: PathBuilder.() -> Unit) {
        path(fill = SolidColor(Color.White), stroke = null, pathBuilder = d)
    }

    /** A drop of paint: the themes the person has made. */
    val OwnThemes: ImageVector by lazy {
        icon("own-themes") {
            stroke { moveTo(14f, 4f); curveTo(14f, 4f, 6.5f, 12f, 6.5f, 16.5f); arcTo(7.5f, 7.5f, 0f, false, false, 21.5f, 16.5f); curveTo(21.5f, 12f, 14f, 4f, 14f, 4f); close() }
        }
    }

    /** A globe: the language Lounge is shown in. */
    val Language: ImageVector by lazy {
        icon("language") {
            stroke { moveTo(4f, 14f); arcTo(10f, 10f, 0f, true, true, 24f, 14f); arcTo(10f, 10f, 0f, true, true, 4f, 14f); close() }
            stroke { moveTo(14f, 4f); arcTo(4.6f, 10f, 0f, false, true, 14f, 24f); arcTo(4.6f, 10f, 0f, false, true, 14f, 4f); close() }
            stroke { moveTo(4.6f, 10.5f); lineTo(23.4f, 10.5f) }
            stroke { moveTo(4.6f, 17.5f); lineTo(23.4f, 17.5f) }
        }
    }

    /** A heart: giving to the project. */
    val Heart: ImageVector by lazy {
        icon("heart") {
            stroke {
                moveTo(14f, 23.5f); curveTo(14f, 23.5f, 4.5f, 17.5f, 4.5f, 10.8f); arcTo(5.3f, 5.3f, 0f, false, true, 14f, 7.6f)
                arcTo(5.3f, 5.3f, 0f, false, true, 23.5f, 10.8f); curveTo(23.5f, 17.5f, 14f, 23.5f, 14f, 23.5f); close()
            }
        }
    }

    /** A sofa: about Lounge itself. */
    val Sofa: ImageVector by lazy {
        icon("sofa") {
            stroke { moveTo(8f, 12.5f); lineTo(8f, 9.5f); arcTo(3f, 3f, 0f, false, true, 11f, 6.5f); lineTo(17f, 6.5f); arcTo(3f, 3f, 0f, false, true, 20f, 9.5f); lineTo(20f, 12.5f) }
            stroke {
                moveTo(5.5f, 12f); arcTo(2.5f, 2.5f, 0f, false, true, 8f, 14.5f); lineTo(8f, 16f); lineTo(20f, 16f); lineTo(20f, 14.5f)
                arcTo(2.5f, 2.5f, 0f, false, true, 25f, 14.5f); lineTo(25f, 19f); arcTo(2f, 2f, 0f, false, true, 23f, 21f); lineTo(5f, 21f)
                arcTo(2f, 2f, 0f, false, true, 3f, 19f); lineTo(3f, 14.5f); arcTo(2.5f, 2.5f, 0f, false, true, 5.5f, 12f); close()
            }
            stroke { moveTo(7f, 21f); lineTo(7f, 23.5f) }
            stroke { moveTo(21f, 21f); lineTo(21f, 23.5f) }
        }
    }

    /** An arrow leaving a frame: goes to the app. */
    val Open: ImageVector by lazy {
        icon("open") {
            stroke { moveTo(12f, 6f); lineTo(7.5f, 6f); arcTo(2.5f, 2.5f, 0f, false, false, 5f, 8.5f); lineTo(5f, 20.5f); arcTo(2.5f, 2.5f, 0f, false, false, 7.5f, 23f); lineTo(19.5f, 23f); arcTo(2.5f, 2.5f, 0f, false, false, 22f, 20.5f); lineTo(22f, 16f) }
            stroke { moveTo(16.5f, 5f); lineTo(23f, 5f); lineTo(23f, 11.5f) }
            stroke { moveTo(23f, 5f); lineTo(13.5f, 14.5f) }
        }
    }

    /** An arrow: one of a notification's own buttons. */
    val Act: ImageVector by lazy {
        icon("act") {
            stroke { moveTo(5f, 14f); lineTo(22.5f, 14f) }
            stroke { moveTo(16f, 7.5f); lineTo(22.5f, 14f); lineTo(16f, 20.5f) }
        }
    }

    /** A cross: puts a notification away. */
    val Dismiss: ImageVector by lazy {
        icon("dismiss") {
            stroke { moveTo(7f, 7f); lineTo(21f, 21f) }
            stroke { moveTo(21f, 7f); lineTo(7f, 21f) }
        }
    }

    /** A cog: the TV's own settings. */
    val Cog: ImageVector by lazy {
        icon("cog") {
            stroke {
                moveTo(12f, 6.5f); lineTo(12.3f, 3.5f); lineTo(15.7f, 3.5f); lineTo(16f, 6.5f); lineTo(17.9f, 7.3f); lineTo(20.2f, 5.4f); lineTo(22.6f, 7.8f); lineTo(20.7f, 10.1f)
                lineTo(21.5f, 12f); lineTo(24.5f, 12.3f); lineTo(24.5f, 15.7f); lineTo(21.5f, 16f); lineTo(20.7f, 17.9f); lineTo(22.6f, 20.2f); lineTo(20.2f, 22.6f); lineTo(17.9f, 20.7f)
                lineTo(16f, 21.5f); lineTo(15.7f, 24.5f); lineTo(12.3f, 24.5f); lineTo(12f, 21.5f); lineTo(10.1f, 20.7f); lineTo(7.8f, 22.6f); lineTo(5.4f, 20.2f); lineTo(7.3f, 17.9f)
                lineTo(6.5f, 16f); lineTo(3.5f, 15.7f); lineTo(3.5f, 12.3f); lineTo(6.5f, 12f); lineTo(7.3f, 10.1f); lineTo(5.4f, 7.8f); lineTo(7.8f, 5.4f); lineTo(10.1f, 7.3f)
                close()
            }
            stroke { moveTo(14f, 10.8f); arcTo(3.2f, 3.2f, 0f, true, true, 14f, 17.2f); arcTo(3.2f, 3.2f, 0f, true, true, 14f, 10.8f); close() }
        }
    }

    /** A house: the default home screen. */
    val Home: ImageVector by lazy {
        icon("home") {
            stroke { moveTo(4f, 13f); lineTo(14f, 4.5f); lineTo(24f, 13f) }
            stroke { moveTo(7f, 11f); lineTo(7f, 23.5f); lineTo(21f, 23.5f); lineTo(21f, 11f) }
            stroke { moveTo(12f, 23.5f); lineTo(12f, 17f); lineTo(16f, 17f); lineTo(16f, 23.5f) }
        }
    }

    /** A plug: plugins. */
    val Plugin: ImageVector by lazy {
        icon("plugin") {
            stroke { moveTo(10f, 3.5f); lineTo(10f, 9f) }
            stroke { moveTo(18f, 3.5f); lineTo(18f, 9f) }
            stroke { moveTo(6.5f, 9f); lineTo(21.5f, 9f); lineTo(21.5f, 13f); arcTo(7.5f, 7.5f, 0f, false, true, 6.5f, 13f); close() }
            stroke { moveTo(14f, 20.5f); lineTo(14f, 25f) }
        }
    }

    /** An arrow into a tray: updates. */
    val Download: ImageVector by lazy {
        icon("download") {
            stroke { moveTo(14f, 4f); lineTo(14f, 17f) }
            stroke { moveTo(8.5f, 11.5f); lineTo(14f, 17f); lineTo(19.5f, 11.5f) }
            stroke { moveTo(4.5f, 18f); lineTo(4.5f, 23.5f); lineTo(23.5f, 23.5f); lineTo(23.5f, 18f) }
        }
    }

    /** A clock: what you open, and when. */
    val Clock: ImageVector by lazy {
        icon("clock") {
            stroke { moveTo(14f, 3.5f); arcTo(10.5f, 10.5f, 0f, true, true, 14f, 24.5f); arcTo(10.5f, 10.5f, 0f, true, true, 14f, 3.5f) }
            stroke { moveTo(14f, 8.5f); lineTo(14f, 14f); lineTo(18.5f, 16.5f) }
        }
    }

    /** A gauge: running lighter or faster. */
    val Gauge: ImageVector by lazy {
        icon("gauge") {
            stroke { moveTo(4.5f, 20f); arcTo(9.5f, 9.5f, 0f, false, true, 23.5f, 20f) }
            stroke { moveTo(14f, 20f); lineTo(19f, 13.5f) }
            fill { moveTo(14f, 18.2f); arcTo(1.8f, 1.8f, 0f, true, true, 14f, 21.8f); arcTo(1.8f, 1.8f, 0f, true, true, 14f, 18.2f) }
        }
    }

    /** Two slow waves: a scene drawn behind the home. */
    val Scene: ImageVector by lazy {
        icon("scene") {
            stroke { moveTo(3.5f, 10f); curveTo(7f, 7f, 10.5f, 7f, 14f, 10f); curveTo(17.5f, 13f, 21f, 13f, 24.5f, 10f) }
            stroke { moveTo(3.5f, 18f); curveTo(7f, 15f, 10.5f, 15f, 14f, 18f); curveTo(17.5f, 21f, 21f, 21f, 24.5f, 18f) }
        }
    }

    /** A remote control: its buttons. */
    val Remote: ImageVector by lazy {
        icon("remote") {
            stroke {
                moveTo(11f, 3f); lineTo(17f, 3f); arcTo(3f, 3f, 0f, false, true, 20f, 6f); lineTo(20f, 22f)
                arcTo(3f, 3f, 0f, false, true, 17f, 25f); lineTo(11f, 25f); arcTo(3f, 3f, 0f, false, true, 8f, 22f)
                lineTo(8f, 6f); arcTo(3f, 3f, 0f, false, true, 11f, 3f); close()
            }
            stroke { moveTo(11.4f, 9.5f); arcTo(2.6f, 2.6f, 0f, true, true, 16.6f, 9.5f); arcTo(2.6f, 2.6f, 0f, true, true, 11.4f, 9.5f); close() }
            fill { moveTo(11f, 16.1f); arcTo(1.1f, 1.1f, 0f, true, true, 13.2f, 16.1f); arcTo(1.1f, 1.1f, 0f, true, true, 11f, 16.1f); close() }
            fill { moveTo(14.8f, 16.1f); arcTo(1.1f, 1.1f, 0f, true, true, 17f, 16.1f); arcTo(1.1f, 1.1f, 0f, true, true, 14.8f, 16.1f); close() }
            fill { moveTo(11f, 20f); arcTo(1.1f, 1.1f, 0f, true, true, 13.2f, 20f); arcTo(1.1f, 1.1f, 0f, true, true, 11f, 20f); close() }
            fill { moveTo(14.8f, 20f); arcTo(1.1f, 1.1f, 0f, true, true, 17f, 20f); arcTo(1.1f, 1.1f, 0f, true, true, 14.8f, 20f); close() }
        }
    }

    /** A phone with apps on it: apps made for phones. */
    val PhoneApps: ImageVector by lazy {
        icon("phone-apps") {
            stroke {
                moveTo(10f, 3f); lineTo(18f, 3f); arcTo(2.5f, 2.5f, 0f, false, true, 20.5f, 5.5f); lineTo(20.5f, 22.5f)
                arcTo(2.5f, 2.5f, 0f, false, true, 18f, 25f); lineTo(10f, 25f); arcTo(2.5f, 2.5f, 0f, false, true, 7.5f, 22.5f)
                lineTo(7.5f, 5.5f); arcTo(2.5f, 2.5f, 0f, false, true, 10f, 3f); close()
            }
            fill { moveTo(10.6f, 7.6f); lineTo(13.2f, 7.6f); lineTo(13.2f, 10.2f); lineTo(10.6f, 10.2f); close() }
            fill { moveTo(14.8f, 7.6f); lineTo(17.4f, 7.6f); lineTo(17.4f, 10.2f); lineTo(14.8f, 10.2f); close() }
            fill { moveTo(10.6f, 11.8f); lineTo(13.2f, 11.8f); lineTo(13.2f, 14.4f); lineTo(10.6f, 14.4f); close() }
            fill { moveTo(14.8f, 11.8f); lineTo(17.4f, 11.8f); lineTo(17.4f, 14.4f); lineTo(14.8f, 14.4f); close() }
        }
    }
}
