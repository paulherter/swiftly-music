package de.paulherter.swiftly.music

import coil3.intercept.Interceptor
import coil3.request.CachePolicy
import coil3.request.ImageResult
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull

/**
 * **The name a picture has on the disk** (Apple `ImageStoreKey`): without the server's address and without the sign-in, which is new at every
 * start. Only for a picture whose address changes with it: a Navidrome cover (its id ends with a fingerprint) and a Jellyfin picture with its
 * `tag`. Null: the picture would stay the old one for good, so it is not kept.
 */
internal fun storeName(address: String): String? {
    val url = address.toHttpUrlOrNull() ?: return null
    if (url.pathSegments.last().removeSuffix(".view") == "getCoverArt") {
        val id = url.queryParameter("id")?.takeIf(Navidrome::matches) ?: return null
        return "/getCoverArt/$id/${url.queryParameter("size") ?: "full"}"
    }
    val names = url.queryParameterNames.filterNot { it.lowercase() in SignIn }
    if (names.none { it.lowercase() == "tag" && !url.queryParameter(it).isNullOrEmpty() }) return null
    return url.encodedPath + names.joinToString("&", "?") { "$it=${url.queryParameter(it).orEmpty()}" }
}

/** `al-0T2ybWQjvdxqwNOncne6N6_374cf57867b98a5b`: kind, id, the picture's fingerprint. */
private val Navidrome = Regex(".*-.*_[0-9a-fA-F]{8,}")
private val SignIn = setOf("api_key", "apikey", "x-emby-token", "x-mediabrowser-token", "token", "access_token", "u", "p", "t", "s")

/** Gives every picture from the network its [storeName] on the disk, or keeps it off the disk. */
internal object KeptCovers : Interceptor {
    override suspend fun intercept(chain: Interceptor.Chain): ImageResult {
        val address = (chain.request.data as? String)?.takeIf { it.startsWith("http") } ?: return chain.proceed()
        val request = chain.request.newBuilder()
        storeName(address)?.let(request::diskCacheKey) ?: request.diskCachePolicy(CachePolicy.DISABLED)
        return chain.withRequest(request.build()).proceed()
    }
}
