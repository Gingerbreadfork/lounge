package tv.lounge.feature.home.screensaver

import android.content.Context
import android.content.res.Resources
import android.os.Build
import androidx.annotation.StringRes
import org.json.JSONArray
import org.json.JSONObject
import tv.lounge.core.CoreClient
import tv.lounge.feature.home.R
import tv.lounge.feature.home.about.shown
import tv.lounge.feature.home.screensaver.flat.FlatScenes

/** A value for one of a program's own uniforms: floats, or a colour as ARGB. */
class ShaderValue(val name: String, val floats: FloatArray = FloatArray(0), val color: Int? = null)

/** A scene: an AGSL program with values for its uniforms, or one of the [flat] ones, and where it came from. */
data class ShaderStyle(
    val id: String,
    val name: String,
    val description: String?,
    val source: String,
    val values: List<ShaderValue>,
    val origin: String,
    /** Fine detail that blurs at half size, so it may climb to full size on a TV that holds it there. */
    val fine: Boolean = false,
    /** Drawn with plain shapes instead of a program, which every TV can do. */
    val flat: Boolean = false,
)

/** The texts that name one of Lounge's own scenes and say what it shows. */
private class SceneWords(@StringRes val name: Int, @StringRes val description: Int)

/** Lounge's own scenes by id. One without an entry keeps the words of its index file. */
private val bundledWords = mapOf(
    "lounge:ink" to SceneWords(R.string.shader_styles_ink_name, R.string.shader_styles_ink_description),
    "lounge:current" to SceneWords(R.string.shader_styles_current_name, R.string.shader_styles_current_description),
    "lounge:rain" to SceneWords(R.string.shader_styles_rain_name, R.string.shader_styles_rain_description),
    "lounge:smoke" to SceneWords(R.string.shader_styles_smoke_name, R.string.shader_styles_smoke_description),
    "lounge:embers" to SceneWords(R.string.shader_styles_embers_name, R.string.shader_styles_embers_description),
    "lounge:shallows" to SceneWords(R.string.shader_styles_shallows_name, R.string.shader_styles_shallows_description),
    "lounge:lava" to SceneWords(R.string.shader_styles_lava_name, R.string.shader_styles_lava_description),
    "lounge:aurora" to SceneWords(R.string.shader_styles_aurora_name, R.string.shader_styles_aurora_description),
    "lounge:silk" to SceneWords(R.string.shader_styles_silk_name, R.string.shader_styles_silk_description),
    "lounge:curtain" to SceneWords(R.string.shader_styles_curtain_name, R.string.shader_styles_curtain_description),
    "lounge:moonpath" to SceneWords(R.string.shader_styles_moonpath_name, R.string.shader_styles_moonpath_description),
    "lounge:city" to SceneWords(R.string.shader_styles_city_name, R.string.shader_styles_city_description),
    "lounge:record" to SceneWords(R.string.shader_styles_record_name, R.string.shader_styles_record_description),
    "lounge:eclipse" to SceneWords(R.string.shader_styles_eclipse_name, R.string.shader_styles_eclipse_description),
    "lounge:gravity" to SceneWords(R.string.shader_styles_gravity_name, R.string.shader_styles_gravity_description),
    "lounge:orbit" to SceneWords(R.string.shader_styles_orbit_name, R.string.shader_styles_orbit_description),
    "lounge:tide" to SceneWords(R.string.shader_styles_tide_name, R.string.shader_styles_tide_description),
    "lounge:lanterns" to SceneWords(R.string.shader_styles_lanterns_name, R.string.shader_styles_lanterns_description),
    "lounge:snow" to SceneWords(R.string.shader_styles_snow_name, R.string.shader_styles_snow_description),
    "lounge:palace" to SceneWords(R.string.shader_styles_palace_name, R.string.shader_styles_palace_description),
    "lounge:matinee" to SceneWords(R.string.shader_styles_matinee_name, R.string.shader_styles_matinee_description),
    "lounge:noir" to SceneWords(R.string.shader_styles_noir_name, R.string.shader_styles_noir_description),
    "lounge:jellyfish" to SceneWords(R.string.shader_styles_jellyfish_name, R.string.shader_styles_jellyfish_description),
    "lounge:dunes" to SceneWords(R.string.shader_styles_dunes_name, R.string.shader_styles_dunes_description),
    "lounge:theatre" to SceneWords(R.string.shader_styles_theatre_name, R.string.shader_styles_theatre_description),
    "lounge:koi" to SceneWords(R.string.shader_styles_koi_name, R.string.shader_styles_koi_description),
    "lounge:deco" to SceneWords(R.string.shader_styles_deco_name, R.string.shader_styles_deco_description),
    "lounge:train" to SceneWords(R.string.shader_styles_train_name, R.string.shader_styles_train_description),
    "lounge:bounce" to SceneWords(R.string.shader_styles_bounce_name, R.string.shader_styles_bounce_description),
)

/** The scene's name in the language of [resources]. Only Lounge's own are translated; the rest arrive worded. */
fun ShaderStyle.nameIn(resources: Resources): String = bundledWords[id]?.let { resources.getString(it.name) } ?: name

/** The line about the scene in the language of [resources]: what it shows, or where it came from. */
fun ShaderStyle.aboutIn(resources: Resources): String {
    val about = bundledWords[id]?.let { resources.getString(it.description) } ?: description ?: origin
    return if (flat) "2D · $about" else about
}

/** One `uniform` a program declares. */
data class UniformDecl(val name: String, val type: String, val components: Int, val color: Boolean, val count: Int = 1) {
    val size: Int get() = components * count
    val isInt: Boolean get() = type.startsWith("int")
}

/** Reading what a program asks for, without compiling it. */
object ShaderSource {
    const val MAX_BYTES = 32 * 1024

    /** The uniforms Lounge sets on every program that declares them. */
    val PROVIDED = setOf("resolution", "time", "hour", "velvet", "horizon", "curtain", "houselight", "ember", "signal", "dust", "noise")
    /** The one input a program may declare: Lounge's tileable noise texture. */
    const val NOISE = "noise"
    private val noiseInput = Regex("uniform\\s+shader\\s+noise\\s*;")

    /** Whether the program samples the noise texture. */
    fun wantsNoise(source: String): Boolean = noiseInput.containsMatchIn(source.replace(comments, " "))

    private val comments = Regex("//[^\\n]*|/\\*.*?\\*/", RegexOption.DOT_MATCHES_ALL)
    private val uniform = Regex("""(layout\s*\(\s*color\s*\)\s*)?uniform\s+(\w+)\s+(\w+)\s*(?:\[\s*(\d+)\s*])?\s*;""")
    private val entry = Regex("""\bmain\s*\(""")

    fun uniforms(source: String): List<UniformDecl> = uniform.findAll(source.replace(comments, " ")).mapNotNull { m ->
        val type = m.groupValues[2]
        val components = componentsOf(type) ?: return@mapNotNull null
        UniformDecl(m.groupValues[3], type, components, m.groupValues[1].isNotEmpty(), m.groupValues[4].toIntOrNull() ?: 1)
    }.toList()

    /** Why a program cannot run as a screensaver, or null when it can be tried. */
    fun problem(source: String): String? {
        if (source.length > MAX_BYTES) return "the program is larger than ${MAX_BYTES / 1024} KB"
        val code = source.replace(comments, " ")
        if (!entry.containsMatchIn(code)) return "the program has no main function"
        uniform.findAll(code).forEach { m ->
            if (m.groupValues[2] == "shader" && m.groupValues[3] == NOISE) return@forEach
            if (componentsOf(m.groupValues[2]) == null) return "uniform ${m.groupValues[3]} is a ${m.groupValues[2]}, which a scene cannot be given"
        }
        return null
    }

    private fun componentsOf(type: String): Int? = when (type) {
        "float", "half", "int" -> 1
        "float2", "half2", "int2" -> 2
        "float3", "half3", "int3" -> 3
        "float4", "half4", "int4", "float2x2", "half2x2" -> 4
        "float3x3", "half3x3" -> 9
        "float4x4", "half4x4" -> 16
        else -> null
    }

    /** "#RRGGBB" or "#AARRGGBB" as ARGB. */
    fun parseColor(text: String): Int? {
        val hex = text.trim().removePrefix("#")
        if (hex.length != 6 && hex.length != 8) return null
        val v = hex.toLongOrNull(16) ?: return null
        return (if (hex.length == 6) v or 0xFF000000L else v).toInt()
    }

    /** Uniform values in the plugin wire format: a number, a list of numbers, or a colour string. */
    fun parseValues(o: JSONObject?): List<ShaderValue> {
        if (o == null) return emptyList()
        return o.keys().asSequence().mapNotNull { k ->
            when (val v = o.get(k)) {
                is Number -> ShaderValue(k, floatArrayOf(v.toFloat()))
                is JSONArray -> ShaderValue(k, FloatArray(v.length()) { v.getDouble(it).toFloat() })
                is String -> parseColor(v)?.let { ShaderValue(k, color = it) }
                else -> null
            }
        }.toList()
    }
}

/** Every abstract scene this TV can show, as a screensaver or a live background: Lounge's own, those from plugins, and local files. */
object ShaderStyles {
    const val PICTURES = "pictures"
    /** Every scene in turn, in shuffled order. */
    const val MIX = "mix"
    private const val SHOWN_IN_MIX = "mix:shown"

    fun all(context: Context, core: CoreClient): List<ShaderStyle> =
        if (Build.VERSION.SDK_INT < 33) flat(context) else bundled(context) + flat(context) + fromPlugins(core) + local(context)

    /** The scenes drawn with plain shapes, on any version of Android. */
    fun flat(context: Context): List<ShaderStyle> = FlatScenes.ids.map { id ->
        val words = bundledWords.getValue(id)
        ShaderStyle(id, context.getString(words.name), context.getString(words.description), source = "", values = emptyList(), origin = "Lounge", flat = true)
    }

    fun find(context: Context, core: CoreClient, id: String): ShaderStyle? = when {
        id in FlatScenes.ids -> flat(context).firstOrNull { it.id == id }
        Build.VERSION.SDK_INT < 33 -> null
        id.startsWith("lounge:") -> bundled(context).firstOrNull { it.id == id }
        id.startsWith("plugin:") -> fromPlugins(core).firstOrNull { it.id == id }
        id.startsWith("local:") -> local(context).firstOrNull { it.id == id }
        else -> null
    }

    /**
     * The scene the mix shows next: one drawn at random from those it has not shown this round
     * and that is not [after], the one on screen, passing over any this TV could not draw. With
     * [advance] it counts as shown; a preview looks without counting.
     */
    fun nextInMix(context: Context, core: CoreClient, advance: Boolean, after: String? = null): ShaderStyle? {
        val memory = SceneMemory(context)
        // One that was too heavy is left out for a number of turns and then tried again.
        val scenes = all(context, core).filter { scene ->
            when (memory.problem(scene)) {
                null -> true
                SceneRecord.HEAVY -> advance && memory.passedOver(scene)
                else -> false
            }
        }
        val prefs = context.getSharedPreferences(SceneMemory.FILE, Context.MODE_PRIVATE)
        val shown = prefs.getString(SHOWN_IN_MIX, null)?.split('\n').orEmpty().filter { it.isNotEmpty() }
        val (id, now) = drawFromMix(scenes.map { it.id }, if (after == null || after in shown) shown else shown + after, kotlin.random.Random.Default) ?: return null
        if (advance) prefs.edit().putString(SHOWN_IN_MIX, now.joinToString("\n")).apply()
        return scenes.firstOrNull { it.id == id }
    }

    /**
     * Draws one of [ids] at random from those not yet in [shown], and gives it with [shown] as
     * it then stands. Once every one has been shown the round starts again, not with the last.
     */
    internal fun drawFromMix(ids: List<String>, shown: List<String>, random: kotlin.random.Random): Pair<String, List<String>>? {
        if (ids.isEmpty()) return null
        val left = ids.filter { it !in shown }
        if (left.isNotEmpty()) {
            val pick = left[random.nextInt(left.size)]
            return pick to shown.filter { it in ids } + pick
        }
        val fresh = ids.filter { it != shown.lastOrNull() }.ifEmpty { ids }
        val pick = fresh[random.nextInt(fresh.size)]
        return pick to listOf(pick)
    }

    fun bundled(context: Context): List<ShaderStyle> = runCatching {
        val index = JSONArray(context.assets.open("screensavers/index.json").bufferedReader().use { it.readText() })
        (0 until index.length()).mapNotNull { i ->
            val o = index.getJSONObject(i)
            val source = runCatching { context.assets.open("screensavers/" + o.getString("file")).bufferedReader().use { it.readText() } }.getOrNull()
                ?: return@mapNotNull null
            val id = "lounge:" + o.getString("id")
            val words = bundledWords[id]
            ShaderStyle(
                id = id,
                name = words?.let { context.getString(it.name) } ?: o.getString("name"),
                description = words?.let { context.getString(it.description) } ?: o.optString("description").ifEmpty { null },
                source = source,
                values = ShaderSource.parseValues(o.optJSONObject("uniforms")),
                origin = "Lounge",
                fine = o.optBoolean("fine"),
            )
        }
    }.getOrDefault(emptyList())

    fun fromPlugins(core: CoreClient): List<ShaderStyle> = core.screensavers().map { s ->
        ShaderStyle(
            id = s.id,
            name = s.name,
            description = s.description,
            source = s.source,
            values = s.uniforms.map { u -> ShaderValue(u.name, u.floats.toFloatArray(), u.colorArgb?.toInt()) },
            origin = s.pluginName,
        )
    }

    /** Programs in the app's `screensavers` folder, for trying one on the TV before packaging it. */
    fun local(context: Context): List<ShaderStyle> {
        val dir = context.getExternalFilesDir("screensavers") ?: return emptyList()
        return dir.listFiles { f -> f.isFile && f.name.endsWith(".agsl") }.orEmpty().sortedBy { it.name }.mapNotNull { f ->
            val source = runCatching { f.readText() }.getOrNull() ?: return@mapNotNull null
            ShaderStyle(
                id = "local:" + f.name,
                name = f.nameWithoutExtension.replace('_', ' ').replace('-', ' ').replaceFirstChar { it.uppercase() },
                description = context.getString(R.string.shader_styles_local_description),
                source = source,
                values = emptyList(),
                origin = context.getString(R.string.shader_styles_local_origin),
            )
        }
    }
}
