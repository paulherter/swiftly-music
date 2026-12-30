package de.paulherter.swiftly.music

import android.app.Application
import coil3.ImageLoader
import coil3.PlatformContext
import coil3.SingletonImageLoader
import coil3.intercept.Interceptor
import coil3.network.okhttp.OkHttpNetworkFetcherFactory
import coil3.request.ErrorResult
import coil3.request.ImageResult
import coil3.request.crossfade
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.music.core.ownHeadersFor
import de.paulherter.swiftly.shared.Texts
import okhttp3.OkHttpClient

class MusicApplication : Application(), SingletonImageLoader.Factory {
    /** The one core of this process. Built when the first window needs it, then it lives without one. */
    val session: MusicSession by lazy { MusicSession(this) }

    override fun onCreate() {
        super.onCreate()
        Texts.load(this)
    }

    /** Covers fade in like the player's pictures and carry the user's own headers for their server. */
    override fun newImageLoader(context: PlatformContext): ImageLoader =
        ImageLoader.Builder(context).crossfade((SwiftlyTokens.Motion.select.response * 1000).toInt())
            .components {
                add(StoredCovers { session.downloads })
                add(KeptCovers)
                add(OkHttpNetworkFetcherFactory(callFactory = {
                    OkHttpClient.Builder().addNetworkInterceptor { chain ->
                        // Per hop: the headers belong to the user's server and stay there when it redirects elsewhere.
                        val request = chain.request().newBuilder()
                        for (header in ownHeadersFor(chain.request().url.toString())) request.header(header.name, header.value)
                        PictureAccess.of(chain.request().url.toString())?.let { request.header("Authorization", it) }
                        chain.proceed(request.build())
                    }.build()
                }))
            }
            .build()
}

/** Without the server a downloaded album shows the cover that was loaded with it (iOS `ImageCache.standIn`). */
private class StoredCovers(private val downloads: () -> DownloadHost) : Interceptor {
    override suspend fun intercept(chain: Interceptor.Chain): ImageResult {
        val result = chain.proceed()
        val address = chain.request.data as? String
        if (result !is ErrorResult || address == null) return result
        val file = downloads().storedCover(address) ?: return result
        return chain.withRequest(chain.request.newBuilder().data(file).build()).proceed()
    }
}
