package de.paulherter.swiftly.music

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Build
import android.util.Log
import de.paulherter.swiftly.music.tv.isTv
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withTimeoutOrNull
import java.net.Inet4Address
import kotlin.coroutines.resume

/**
 * **Finds the Sonos speakers in the network** (iOS `SonosDiscovery`) and tells the core their addresses; the rest is the core's. As on Apple
 * not on a TV. Up to target SDK 36 this needs no permission; from 37 on it is `ACCESS_LOCAL_NETWORK`, asked at runtime.
 * Main thread only.
 */
internal class SonosDiscovery(private val context: Context, private val connect: ConnectModel, private val scope: CoroutineScope) {
    private val system = context.getSystemService(NsdManager::class.java)
    private var search: Search? = null

    fun start() {
        // A test must never find the real speakers of a house.
        if (search != null || context.isTv || MusicProof.runs || Build.HARDWARE in Emulators) return
        val next = Search()
        search = next
        runCatching { system.discoverServices(SERVICE, NsdManager.PROTOCOL_DNS_SD, next) }.onFailure { Log.w(LogTag, "speakers not searched: ${it.javaClass.simpleName}"); search = null }
    }

    fun stop() {
        val last = search ?: return
        search = null
        last.speakers.end()
        // Throws when the search never began.
        runCatching { system.stopServiceDiscovery(last) }
    }

    /** One search from start to stop. The system calls from a thread of its own. */
    private inner class Search : NsdManager.DiscoveryListener {
        private val services = HashMap<String, NsdServiceInfo>()
        val speakers = SonosSpeakers(::ask, { host, name -> connect.sonosFound(host, PORT, name) }, { host -> connect.sonosLost(host, PORT) })

        override fun onServiceFound(serviceInfo: NsdServiceInfo) = here { services[serviceInfo.serviceName] = serviceInfo; speakers.seen(serviceInfo.serviceName) }
        override fun onServiceLost(serviceInfo: NsdServiceInfo) = here { services -= serviceInfo.serviceName; speakers.gone(serviceInfo.serviceName) }
        // The next start searches again.
        override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) = here { Log.w(LogTag, "speakers not searched: $errorCode"); search = null }
        override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) {}
        override fun onDiscoveryStarted(serviceType: String) {}
        override fun onDiscoveryStopped(serviceType: String) {}

        private fun here(what: () -> Unit) { scope.launch { if (search === this@Search) what() } }

        private fun ask(name: String) {
            scope.launch {
                var host: String? = null
                var tries = 0
                while (host == null && tries < TRIES && search === this@Search) {
                    if (tries++ > 0) delay(AGAIN_MS)
                    host = services[name]?.let { address(it) }
                }
                speakers.answered(name, host)
            }
        }

        // Its successor exists from Android 14 on only; this one works everywhere, one question at a time.
        @Suppress("DEPRECATION")
        private suspend fun address(service: NsdServiceInfo): String? = withTimeoutOrNull(WAIT_MS) {
            suspendCancellableCoroutine<String?> { answer ->
                system.resolveService(service, object : NsdManager.ResolveListener {
                    override fun onResolveFailed(serviceInfo: NsdServiceInfo, errorCode: Int) { if (answer.isActive) answer.resume(null) }
                    override fun onServiceResolved(serviceInfo: NsdServiceInfo) { if (answer.isActive) answer.resume(serviceInfo.ipv4()) }
                })
            }
        }
    }

    private companion object {
        const val SERVICE = "_sonos._tcp"
        /** Where every speaker listens, whatever port the service names. */
        val PORT: UShort = 1400u
        const val TRIES = 3
        const val AGAIN_MS = 1_000L
        const val WAIT_MS = 10_000L
        val Emulators = setOf("ranchu", "goldfish")
    }
}

/** The speakers list their members by IPv4, and an IPv6 address with a zone does not fit a URL. */
@Suppress("DEPRECATION")
private fun NsdServiceInfo.ipv4(): String? =
    (if (Build.VERSION.SDK_INT >= 34) hostAddresses else listOfNotNull(host)).firstOrNull { it is Inet4Address }?.hostAddress

/** **Which speakers the core knows**, without Android. The system answers one question at a time, so [ask] waits for [answered]. */
internal class SonosSpeakers(private val ask: (name: String) -> Unit, private val found: (host: String, name: String) -> Unit, private val lost: (host: String) -> Unit) {
    private val waiting = LinkedHashSet<String>()
    private var asked: String? = null
    /** The one that is asked about went away meanwhile. */
    private var left = false
    private var ended = false
    private val known = HashMap<String, String>()

    fun seen(name: String) {
        if (name == asked) { left = false; return }
        if (name in known) return
        waiting += name
        next()
    }

    fun gone(name: String) {
        waiting -= name
        if (name == asked) left = true
        known.remove(name)?.let(lost)
    }

    fun answered(name: String, host: String?) {
        if (ended || name != asked) return
        asked = null
        if (host != null && !left) { known[name] = host; found(host, name) }
        next()
    }

    /** The search ends: the core forgets them all. */
    fun end() {
        ended = true
        known.values.forEach(lost)
        known.clear()
    }

    private fun next() {
        if (asked != null) return
        val name = waiting.firstOrNull() ?: return
        waiting -= name
        asked = name
        left = false
        ask(name)
    }
}
