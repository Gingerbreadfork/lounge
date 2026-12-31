package tv.lounge.update

/** Two sentences one after the other, with a space between them unless the first ends in a full-width mark, as Chinese does. */
fun twoSentences(first: String, second: String): String = if (first.endsWith('。') || first.endsWith('？') || first.endsWith('！')) first + second else "$first $second"
