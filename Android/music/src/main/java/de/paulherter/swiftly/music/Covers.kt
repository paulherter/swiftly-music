package de.paulherter.swiftly.music

import android.content.Context
import android.graphics.Bitmap
import android.util.LruCache
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import coil3.SingletonImageLoader
import coil3.request.CachePolicy
import coil3.request.ImageRequest
import coil3.request.SuccessResult
import coil3.request.allowHardware
import coil3.toBitmap
import de.paulherter.swiftly.music.core.ImageUrls
import de.paulherter.swiftly.music.core.Rgb
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import java.nio.ByteBuffer
import java.util.concurrent.ConcurrentHashMap

/** The address for a picture about this wide, else the next one there is. */
val ImageUrls.small: String? get() = px300 ?: px600 ?: px120 ?: px1000 ?: px1200
val ImageUrls.large: String? get() = px600 ?: px1000 ?: px1200 ?: px300 ?: px120
/** The other sizes, for a page's ground: the one the touched tile left behind gives the same colours at once. */
val ImageUrls.near: List<String> get() = listOfNotNull(px300, px600, px120, px1000, px1200)
val ImageUrls.full: String? get() = px1000 ?: px1200 ?: px600 ?: px300 ?: px120

val Rgb.color: Color get() = Color(r.toInt(), g.toInt(), b.toInt())

/** A picture as the core takes it: four bytes a pixel, rows packed. */
class Pixels(val bytes: ByteArray, val width: Int, val height: Int)

/** The colours of a cover need no more than this many pixels a side. */
private const val TintSide = 64

/** The same picture with pixels that can be read. */
fun Bitmap.readable(): Bitmap = if (config == Bitmap.Config.ARGB_8888) this else copy(Bitmap.Config.ARGB_8888, false) ?: this

fun Bitmap.rgba(side: Int = TintSide): Pixels {
    val small = readable().let { if (it.width <= side && it.height <= side) it else Bitmap.createScaledBitmap(it, side, side, true) }
    val bytes = ByteBuffer.allocate(small.rowBytes * small.height).also { small.copyPixelsToBuffer(it) }.array()
    val row = small.width * 4
    if (small.rowBytes == row) return Pixels(bytes, small.width, small.height)
    val packed = ByteArray(row * small.height)
    for (y in 0 until small.height) bytes.copyInto(packed, y * row, y * small.rowBytes, y * small.rowBytes + row)
    return Pixels(packed, small.width, small.height)
}

/** Pictures that are only handed out with the sign-in of the service they come from: the address and what to say there. */
object PictureAccess {
    private val lent = ConcurrentHashMap<String, String>()
    fun lend(url: String?, auth: String?) { if (url != null && auth != null) lent[url] = auth }
    fun of(url: String): String? = lent[url]
}

/** Decoded covers outside the pages: for the system's card, the tint and the ground of a page. */
class Covers(private val context: Context) {
    private val grounds = LruCache<String, ImageBitmap>(HELD_GROUNDS)
    private val computing = Mutex()

    /** [held]: only when it is on this device already, never over the network. */
    suspend fun bitmap(url: String, held: Boolean = false): Bitmap? {
        val request = ImageRequest.Builder(context).data(url).allowHardware(false).apply { if (held) networkCachePolicy(CachePolicy.DISABLED) }.build()
        return (SingletonImageLoader.get(context).execute(request) as? SuccessResult)?.image?.toBitmap()
    }

    /** The picture at [url]; one that does not come is asked for again when the server is back. */
    suspend fun awaited(url: String): Bitmap {
        while (true) {
            val round = ServerReturn.round
            bitmap(url)?.let { return it }
            ServerReturn.after(round)
        }
    }

    fun heldGround(url: String): ImageBitmap? = grounds.get(url)

    /** The ground made from the cover (`CoverGround`), computed once per cover; [near]: the same picture in other sizes, taken when one is here. */
    suspend fun ground(url: String, near: List<String> = emptyList()): ImageBitmap? {
        grounds.get(url)?.let { return it }
        val cover = (listOf(url) + (near - url)).takeIf { near.isNotEmpty() }?.firstNotNullOfOrNull { bitmap(it, held = true) } ?: bitmap(url) ?: return null
        // The song's start and the opening player ask for the same one: the second waits instead of computing it again.
        return computing.withLock { grounds.get(url) ?: withContext(Dispatchers.Default) { CoverGround.image(cover) }.asImageBitmap().also { grounds.put(url, it) } }
    }

    private companion object { const val HELD_GROUNDS = 12 }
}

/** The ground of the cover at [url]: the held one in the first frame, else as soon as it is computed. The last one stays until then. */
@Composable
fun rememberCoverGround(covers: Covers, url: String?, near: List<String> = emptyList()): ImageBitmap? {
    val ground by produceState(url?.let { covers.heldGround(it) }, url) {
        while (true) {
            val round = ServerReturn.round
            value = url?.let { covers.ground(it, near) }
            if (url == null || value != null) break
            // It did not come: once more when the server is back.
            ServerReturn.after(round)
        }
    }
    return ground
}
