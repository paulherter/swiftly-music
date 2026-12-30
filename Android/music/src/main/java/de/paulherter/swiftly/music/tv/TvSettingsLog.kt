package de.paulherter.swiftly.music.tv

import java.io.ByteArrayOutputStream
import java.net.Inet4Address
import java.net.NetworkInterface
import java.net.ServerSocket
import java.net.Socket
import java.security.MessageDigest
import java.security.SecureRandom
import kotlin.concurrent.thread

/**
 * **The log on the local network** (`MusicTVLogLinkModel.swift`): the secret in the path and what a request gets back. The twin of
 * `crates/swiftly-support/src/log_link.rs`, rule for rule, because the Music core does not export it; once it does, this class goes.
 */
internal class TvLogLink(random: ByteArray, body: String) {
    /** [bytes]: the complete HTTP response, head and body. [served]: the file was sent. */
    class Answer(val bytes: ByteArray, val served: Boolean)

    private val token = random.take(TOKEN_LENGTH).map { ALPHABET[it.toInt() and 31] }.joinToString("")
    private val body = body.toByteArray()
    private var serves = 0

    init { require(random.size >= TOKEN_LENGTH) { "the secret needs more random bytes" } }

    fun url(host: String, port: Int): String = "http://${if (':' in host && !host.startsWith("[")) "[$host]" else host}:$port/$token/$FILE_NAME"

    /** The answer to one request head (everything up to the empty line). */
    fun answer(request: ByteArray): Answer {
        val text = runCatching { Charsets.UTF_8.newDecoder().decode(java.nio.ByteBuffer.wrap(request)).toString() }.getOrNull() ?: return plain(400, "Bad Request")
        val parts = text.takeWhile { it != '\r' && it != '\n' }.split(' ')
        if (parts.size != 3 || !parts[2].startsWith("HTTP/1.")) return plain(400, "Bad Request")
        if (parts[0] != "GET") return plain(405, "Method Not Allowed")
        val path = parts[1].takeWhile { it != '?' && it != '#' }
        // Compares without stopping at the first difference.
        if (!MessageDigest.isEqual(path.toByteArray(), "/$token/$FILE_NAME".toByteArray()) || !takeServe()) return plain(404, "Not Found")
        val head = "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Disposition: attachment; filename=\"$FILE_NAME\"\r\n" +
            "Content-Length: ${body.size}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n"
        return Answer(head.toByteArray() + body, true)
    }

    @Synchronized
    private fun takeServe(): Boolean = (serves < MAX_SERVES).also { if (it) serves++ }

    private fun plain(status: Int, reason: String) =
        Answer("HTTP/1.1 $status $reason\r\nContent-Length: 0\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n".toByteArray(), false)

    companion object {
        /** 32 signs without the ones that look alike, so five bits of a byte pick one evenly. */
        private const val ALPHABET = "23456789ABCDEFGHJKMNPQRSTUVWXYZ_"
        const val TOKEN_LENGTH = 12
        /** A phone asks once, some twice; after that the address is dead. */
        const val MAX_SERVES = 3
        const val MAX_REQUEST = 8192
        const val FILE_NAME = "Swiftly-Protokoll.txt"
    }
}

/** Serves the log for as long as its page is open; it owns only the socket and the address of the TV. */
internal class TvLogServer {
    private var socket: ServerSocket? = null
    private var stopped = false

    /** The address for the code, or null when the TV has no address in the network or the socket did not open. Not on the main thread. */
    fun start(body: String): String? {
        val host = localAddress() ?: return null
        val link = TvLogLink(ByteArray(TvLogLink.TOKEN_LENGTH).also { SecureRandom().nextBytes(it) }, body)
        val server = open() ?: return null
        thread(name = "TvLogServer", isDaemon = true) {
            while (!server.isClosed) {
                val client = runCatching { server.accept() }.getOrNull() ?: break
                runCatching { client.use { serve(it, link) } }
            }
        }
        return link.url(host, server.localPort)
    }

    @Synchronized
    private fun open(): ServerSocket? = if (stopped) null else runCatching { ServerSocket(0) }.getOrNull().also { socket = it }

    @Synchronized
    fun stop() {
        stopped = true
        runCatching { socket?.close() }
        socket = null
    }

    private fun serve(client: Socket, link: TvLogLink) {
        // A request is short; a silent client must not hold the loop.
        client.soTimeout = SILENT_MS
        val head = ByteArrayOutputStream()
        val buffer = ByteArray(2048)
        while (head.size() < TvLogLink.MAX_REQUEST && "\r\n\r\n" !in head.toByteArray().toString(Charsets.ISO_8859_1)) {
            val count = client.getInputStream().read(buffer)
            if (count < 0) break
            head.write(buffer, 0, count)
        }
        client.getOutputStream().apply { write(link.answer(head.toByteArray()).bytes); flush() }
    }

    private fun localAddress(): String? = runCatching {
        NetworkInterface.getNetworkInterfaces().toList().filter { it.isUp && !it.isLoopback && !it.isVirtual }
            .flatMap { it.inetAddresses.toList() }.firstOrNull { it is Inet4Address && it.isSiteLocalAddress }?.hostAddress
    }.getOrNull()

    private companion object { const val SILENT_MS = 3000 }
}
