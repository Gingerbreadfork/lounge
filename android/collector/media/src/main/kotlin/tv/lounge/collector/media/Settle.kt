package tv.lounge.collector.media

import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.buffer
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.produceIn

/**
 * Passes on the latest value [ms] after the first of a run, so a burst becomes one value. A steady
 * stream still comes through once every [ms], and the last value of a run is always passed on.
 */
fun <T> Flow<T>.settle(ms: Long): Flow<T> = flow {
    coroutineScope {
        val values = buffer(Channel.CONFLATED).produceIn(this)
        for (first in values) {
            delay(ms)
            emit(values.tryReceive().getOrNull() ?: first)
        }
    }
}
