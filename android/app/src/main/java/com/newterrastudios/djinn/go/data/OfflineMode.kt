package com.newterrastudios.djinn.go.data

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import java.io.IOException

/** Part of the message of a request stopped by offline mode: it survives the trip through the player. */
const val OFFLINE_MARK = "offline mode is on"

/** Offline mode stopped a request before anything was sent. */
class OfflineModeOn : IOException(OFFLINE_MARK)

/** Whether this failure, or what caused it, was offline mode stopping a request. */
fun Throwable?.isOfflineMode(): Boolean =
    generateSequence(this) { it.cause }.take(10).any { OFFLINE_MARK in it.message.orEmpty() }

/** Why GO is offline, or that it isn't. */
enum class Offline { No, Chosen, MobileData, LocalOnly }

/**
 * Whether GO is offline. [free] is a connection that costs nothing to use;
 * without one (mobile data, another phone's hotspot, or nothing at all) the
 * mobile data choice keeps GO offline. As a [local] player there's no server
 * to ask, so nothing is ever sent.
 */
fun offlineNow(chosen: Boolean, onMobile: Boolean, free: Boolean, local: Boolean = false): Offline = when {
    local -> Offline.LocalOnly
    chosen -> Offline.Chosen
    onMobile && !free -> Offline.MobileData
    else -> Offline.No
}

/**
 * Offline mode: GO works from what's on the phone and sends nothing. Turned on
 * by hand, or by itself away from Wi-Fi. `GoApi` asks [blocks] before every
 * request, so nothing in the app has to remember to.
 */
class OfflineMode(context: Context) {
    private val prefs = context.getSharedPreferences(SETTINGS_FILE, Context.MODE_PRIVATE)
    private val network = context.applicationContext.getSystemService(ConnectivityManager::class.java)

    private val _chosen = MutableStateFlow(prefs.getBoolean(CHOSEN, false))
    private val _onMobile = MutableStateFlow(prefs.getBoolean(ON_MOBILE, false))
    private val _local = MutableStateFlow(prefs.getBoolean(LOCAL, false))
    private val _now = MutableStateFlow(read())

    /** The switch. */
    val chosen: StateFlow<Boolean> = _chosen

    /** Go offline by itself on mobile data. */
    val onMobile: StateFlow<Boolean> = _onMobile

    /** GO is a player for the Music Folder, with no server. */
    val local: StateFlow<Boolean> = _local

    /** Whether GO is offline right now, and why. */
    val now: StateFlow<Offline> = _now

    init {
        runCatching {
            network?.registerDefaultNetworkCallback(
                object : ConnectivityManager.NetworkCallback() {
                    override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) = update(isFree(caps))
                    override fun onLost(network: Network) = update(false)
                },
            )
        }
    }

    fun choose(on: Boolean) {
        prefs.edit().putBoolean(CHOSEN, on).apply()
        _chosen.value = on
        _now.value = read()
    }

    fun chooseOnMobile(on: Boolean) {
        prefs.edit().putBoolean(ON_MOBILE, on).apply()
        _onMobile.value = on
        _now.value = read()
    }

    fun chooseLocal(on: Boolean) {
        prefs.edit().putBoolean(LOCAL, on).apply()
        _local.value = on
        _now.value = read()
    }

    /**
     * Asked before every request. Looks at the connection itself rather than
     * the last thing heard: the first request after leaving Wi-Fi may come
     * before Android has said so.
     */
    fun blocks(): Boolean {
        if (_chosen.value || _local.value) return true
        return _onMobile.value && !isFree(capabilities())
    }

    private fun read() = offlineNow(_chosen.value, _onMobile.value, isFree(capabilities()), _local.value)

    private fun update(free: Boolean) {
        _now.value = offlineNow(_chosen.value, _onMobile.value, free, _local.value)
    }

    private fun capabilities(): NetworkCapabilities? =
        runCatching { network?.getNetworkCapabilities(network.activeNetwork) }.getOrNull()

    private fun isFree(caps: NetworkCapabilities?): Boolean =
        caps != null &&
            !caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) &&
            caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)

    private companion object {
        const val CHOSEN = "offline_mode"
        const val ON_MOBILE = "offline_on_mobile"
        const val LOCAL = "local_only"
    }
}
