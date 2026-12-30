package de.paulherter.swiftly.music

import android.content.Context
import android.os.SystemClock
import android.os.storage.StorageManager
import android.util.Log
import de.paulherter.swiftly.music.core.Connection
import de.paulherter.swiftly.music.core.DiskFile
import de.paulherter.swiftly.music.core.DownloadCommand
import de.paulherter.swiftly.music.core.NetworkKind
import de.paulherter.swiftly.music.core.SmartDownloadsIntent
import de.paulherter.swiftly.music.core.SmartDownloadsState
import de.paulherter.swiftly.music.core.SmartDownloadsVm
import de.paulherter.swiftly.music.core.ownHeadersFor
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import okhttp3.Call
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import java.io.File
import java.io.IOException
import java.util.concurrent.ConcurrentHashMap

/**
 * **Carries out what the core's download manager orders** (iOS `MusicDownloadHost`): loads files, lists and deletes them, wakes it up.
 * It decides nothing. Main thread only; the files load off it.
 */
class DownloadHost(private val context: Context, private val vm: SmartDownloadsVm, private val scope: CoroutineScope, private val folder: File) {
    // A redirect is followed by hand: another server gets no own headers.
    private val http = OkHttpClient.Builder().followRedirects(false).followSslRedirects(false).build()
    private val calls = ConcurrentHashMap<ULong, Call>()
    private var wake: Job? = null
    /** What loads right now. */
    private val active = HashSet<ULong>()

    fun send(intent: SmartDownloadsIntent) { vm.send(intent); work() }

    /** After every own intent and every change of the view model. */
    fun work() {
        for (command in vm.takeCommands()) run(command)
        val state = vm.view().state as? SmartDownloadsState.Downloading
        DownloadService.show(context, active.isNotEmpty(), state?.let { it.done.toInt() to it.total.toInt() })
    }

    /** The app came to the front: what loads may keep the app alive again. */
    fun front() { DownloadService.allowed(); work() }

    fun network(connection: Connection) = send(SmartDownloadsIntent.NetworkChanged(when (connection) {
        Connection.WIFI -> NetworkKind.WIFI
        Connection.CELLULAR -> NetworkKind.CELLULAR
        Connection.NONE -> NetworkKind.NONE
    }, now()))

    /** The cover that was loaded with an album or a playlist, for the picture at this address of the server. */
    suspend fun storedCover(address: String): File? = withContext(Dispatchers.IO) { vm.storedCover(address)?.let(::file)?.takeIf { it.isFile } }

    /** Tells the core how much room is left, as the system would grant it. */
    fun freeSpace() {
        scope.launch {
            val bytes = withContext(Dispatchers.IO) {
                try {
                    val storage = context.getSystemService(StorageManager::class.java)
                    storage.getAllocatableBytes(storage.getUuidForPath(context.filesDir))
                } catch (e: IOException) {
                    Log.w(LogTag, "free space unknown", e)
                    null
                }
            }
            send(SmartDownloadsIntent.SetFreeSpace(bytes?.toULong()))
        }
    }

    private fun now(): Double = SystemClock.elapsedRealtime() / 1000.0

    private fun run(command: DownloadCommand) {
        when (command) {
            is DownloadCommand.Download -> load(command.transfer, command.url, command.path)
            is DownloadCommand.DownloadCover -> load(command.transfer, command.url, command.path)
            is DownloadCommand.Cancel -> { active.remove(command.transfer); calls.remove(command.transfer)?.cancel() }
            is DownloadCommand.Delete -> file(command.path)?.let { file -> scope.launch(Dispatchers.IO) { if (file.isFile) file.delete() } }
            is DownloadCommand.WakeAt -> {
                wake?.cancel()
                wake = scope.launch { delay(((command.at - now()) * 1000).toLong().coerceAtLeast(0)); wake = null; send(SmartDownloadsIntent.Tick(now())) }
            }
            is DownloadCommand.ListFolder -> scope.launch {
                val files = withContext(Dispatchers.IO) { file(command.path)?.listFiles().orEmpty().filter { it.isFile }.map { DiskFile(it.name, it.length().toULong()) } }
                send(SmartDownloadsIntent.FolderListed(files))
            }
        }
    }

    /** The file inside the app's own folder; a path that leads out of it is refused. */
    private fun file(path: String): File? =
        if (path.startsWith("/") || path.split("/").any { it == ".." }) { Log.w(LogTag, "download path refused"); null } else File(folder, path)

    private fun load(transfer: ULong, url: String, path: String) {
        val target = file(path) ?: return send(SmartDownloadsIntent.TransferFailed(transfer, true))
        active += transfer
        scope.launch(Dispatchers.IO) {
            val part = File(target.path + ".part")
            val outcome = try {
                fetch(transfer, url).use { response -> store(transfer, response, target, part) }
            } catch (e: IOException) {
                part.delete()
                SmartDownloadsIntent.TransferFailed(transfer, false).takeIf { calls.containsKey(transfer) }
            } catch (e: IllegalArgumentException) {
                // Not an address at all.
                SmartDownloadsIntent.TransferFailed(transfer, true)
            }
            calls.remove(transfer)
            // Null: the core called it off and expects no answer.
            if (outcome != null) withContext(Dispatchers.Main) { active -= transfer; send(outcome); if (outcome is SmartDownloadsIntent.TransferFinished) freeSpace() }
        }
    }

    private fun fetch(transfer: ULong, url: String): Response {
        var address = url
        val host = Request.Builder().url(url).build().url.host
        repeat(REDIRECTS) {
            val request = Request.Builder().url(address)
            if (request.build().url.host == host) for (header in ownHeadersFor(url)) request.header(header.name, header.value)
            val call = http.newCall(request.build())
            calls[transfer] = call
            val response = call.execute()
            val next = if (response.isRedirect) response.header("Location")?.let { response.request.url.resolve(it) } else null
            if (next == null) return response
            response.close()
            address = next.toString()
        }
        throw IOException("too many redirects")
    }

    private fun store(transfer: ULong, response: Response, target: File, part: File): SmartDownloadsIntent {
        if (!response.isSuccessful) return SmartDownloadsIntent.TransferFailed(transfer, response.code in 400..499 && response.code != 401 && response.code != 403)
        val body = response.body ?: return SmartDownloadsIntent.TransferFailed(transfer, false)
        val total = body.contentLength().takeIf { it >= 0 }
        target.parentFile?.mkdirs()
        var done = 0L
        var told = 0L
        part.outputStream().use { out ->
            val source = body.byteStream()
            val buffer = ByteArray(CHUNK)
            while (true) {
                val count = source.read(buffer)
                if (count < 0) break
                out.write(buffer, 0, count)
                done += count
                val at = SystemClock.elapsedRealtime()
                if (at - told >= TELL_MS) {
                    told = at
                    val so = done.toULong()
                    scope.launch { send(SmartDownloadsIntent.TransferProgress(transfer, so, total?.toULong())) }
                }
            }
        }
        if (total != null && done != total) throw IOException("ended early")
        if (!part.renameTo(target)) throw IOException("could not be put in place")
        return SmartDownloadsIntent.TransferFinished(transfer, done.toULong())
    }

    private companion object {
        const val REDIRECTS = 6
        const val CHUNK = 64 * 1024
        const val TELL_MS = 250L
    }
}
