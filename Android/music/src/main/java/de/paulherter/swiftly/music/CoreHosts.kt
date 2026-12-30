package de.paulherter.swiftly.music

import android.content.Context
import android.util.Log
import de.paulherter.swiftly.music.core.HttpFailure
import de.paulherter.swiftly.music.core.MusicPlatform
import de.paulherter.swiftly.music.core.NetHeader
import de.paulherter.swiftly.music.core.NetMethod
import de.paulherter.swiftly.music.core.NetRequest
import de.paulherter.swiftly.music.core.StreamHttp
import de.paulherter.swiftly.music.core.StreamSink
import de.paulherter.swiftly.music.host.AndroidHttpClient
import okhttp3.Call
import okhttp3.Callback
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import java.io.File
import java.io.IOException
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicLong

const val LogTag = "SwiftlyMusic"

class AndroidMusicPlatform(context: Context) : MusicPlatform {
    private val folder = File(context.filesDir, "de.paulherter.swiftly.music").absolutePath
    override fun deviceName(): String = "Swiftly Music (Android)"
    override fun log(line: String) { Log.i(LogTag, line) }
    override fun dataDir(): String = folder
}

/**
 * Sound as it arrives, so a song the server converts starts with its first bytes (iOS `StreamHost`): 15 seconds without data end it,
 * the failure codes are those of [AndroidHttpClient].
 */
class AndroidStreamHttp : StreamHttp {
    private val http = OkHttpClient.Builder()
        .connectTimeout(SILENCE_SECONDS, TimeUnit.SECONDS).readTimeout(SILENCE_SECONDS, TimeUnit.SECONDS).build()
    private val still = http.newBuilder().followRedirects(false).followSslRedirects(false).build()
    private val ids = AtomicLong(1)
    private val calls = ConcurrentHashMap<Long, Call>()

    override fun open(request: NetRequest, sink: StreamSink): ULong {
        val id = ids.getAndIncrement()
        val call = try {
            val body = request.body?.toRequestBody() ?: if (request.method in NeedsBody) ByteArray(0).toRequestBody() else null
            val built = Request.Builder().url(request.url).method(request.method.name, body)
            for (header in request.headers) built.addHeader(header.name, header.value)
            (if (request.noRedirects) still else http).newCall(built.build())
        } catch (e: IllegalArgumentException) {
            sink.fail(BAD_ADDRESS, e.message.orEmpty())
            return id.toULong()
        }
        calls[id] = call
        call.enqueue(object : Callback {
            override fun onFailure(call: Call, e: IOException) { calls.remove(id); report(sink, call, e) }

            override fun onResponse(call: Call, response: Response) {
                try {
                    response.use { pass(it, sink) }
                } catch (e: IOException) {
                    report(sink, call, e)
                } finally {
                    calls.remove(id)
                }
            }
        })
        return id.toULong()
    }

    override fun cancel(id: ULong) { calls.remove(id.toLong())?.cancel() }

    private fun pass(response: Response, sink: StreamSink) {
        sink.head(response.code.toUShort(), response.headers.map { (name, value) -> NetHeader(name, value) }, response.request.url.toString())
        val source = response.body?.byteStream()
        val buffer = ByteArray(CHUNK)
        while (source != null) {
            val count = source.read(buffer)
            if (count < 0) break
            if (count > 0) sink.chunk(buffer.copyOf(count))
        }
        sink.finish()
    }

    private fun report(sink: StreamSink, call: Call, e: IOException) {
        when (val failure = AndroidHttpClient.failure(e, call.isCanceled())) {
            is HttpFailure.Network -> sink.fail(failure.code, "")
            is HttpFailure.Certificate -> sink.fail(failure.code, failure.text)
            is HttpFailure.Cancelled -> sink.fail(CANCELLED, "")
            is HttpFailure.Other -> sink.fail(UNKNOWN, failure.detail)
        }
    }

    private companion object {
        const val SILENCE_SECONDS = 15L
        const val CHUNK = 32 * 1024
        const val CANCELLED = -999
        const val UNKNOWN = -1
        const val BAD_ADDRESS = -1000
        val NeedsBody = setOf(NetMethod.POST, NetMethod.PUT, NetMethod.PATCH)
    }
}
