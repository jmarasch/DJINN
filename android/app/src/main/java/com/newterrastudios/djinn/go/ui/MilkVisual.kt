package com.newterrastudios.djinn.go.ui

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Color
import android.util.Base64
import android.webkit.JavascriptInterface
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.media3.common.util.UnstableApi
import com.newterrastudios.djinn.go.data.MilkStore
import com.newterrastudios.djinn.go.player.BANDS
import com.newterrastudios.djinn.go.player.SoundFrame
import com.newterrastudios.djinn.go.player.SoundReader
import com.newterrastudios.djinn.go.player.Spectrum
import com.newterrastudios.djinn.go.player.WAVE_POINTS
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonObject
import java.io.ByteArrayInputStream
import java.io.IOException

/** The made-up address the MilkDrop frame is served at, from the app's own files. */
private const val HOST = "djinn.app"

/** Seconds one preset fades into the next. */
private const val BLEND_SECONDS = 2.5

/** The sound is handed over at most this often (a thirtieth of a second). */
private const val SOUND_EVERY_NANOS = 33_000_000L

/** The app carries the MilkDrop frame (built with the web app). */
fun hasMilkDrop(context: Context): Boolean =
    runCatching { context.assets.open("milkdrop/milkdrop.html").close() }.isSuccess

/** DJINN's own MilkDrop presets, by name (`warp`, `ring`, ...). */
fun ownMilkPresets(context: Context): List<String> =
    context.assets.list("milkdrop/own").orEmpty().filter { it.endsWith(".milk") }.map { it.removeSuffix(".milk") }.sorted()

/**
 * A MilkDrop preset, drawn by the same frame node screens use (Butterchurn,
 * in a web view, from the app's own files): `own:<name>` for DJINN's own, or
 * `added:<name>` for one installed on the server and kept here. The page can
 * reach nothing but those files, and says only that it's ready or that a
 * preset failed.
 */
@UnstableApi
@SuppressLint("SetJavaScriptEnabled")
@Composable
fun MilkVisual(id: String, milk: MilkStore, onFailed: () -> Unit, modifier: Modifier = Modifier) {
    val context = LocalContext.current
    val owner = LocalLifecycleOwner.current
    val failed by rememberUpdatedState(onFailed)
    val frame = remember { MilkFrame(context) }
    DisposableEffect(frame) {
        frame.onFailed = { failed() }
        onDispose { frame.close() }
    }
    DisposableEffect(owner) {
        val watcher = LifecycleEventObserver { _, event ->
            when (event) {
                Lifecycle.Event.ON_RESUME -> frame.view.onResume()
                Lifecycle.Event.ON_PAUSE -> frame.view.onPause()
                else -> Unit
            }
        }
        owner.lifecycle.addObserver(watcher)
        onDispose { owner.lifecycle.removeObserver(watcher) }
    }
    LaunchedEffect(id) {
        val name = id.removePrefix("added:")
        if (id.startsWith("added:")) {
            val text = milk.text(name)
            if (text == null) failed() else frame.show(id, text, milk.texturesFor(text))
        } else {
            frame.show(id.removePrefix("own:"), null, emptyMap())
        }
    }
    LaunchedEffect(frame) {
        val sound = SoundReader(Spectrum.analyzer)
        var last = 0L
        while (true) {
            withFrameNanos { now ->
                sound.read(now, Spectrum.leadMs)
                if (now - last >= SOUND_EVERY_NANOS) {
                    last = now
                    frame.hear(sound.frame, Spectrum.intensity)
                }
            }
        }
    }
    AndroidView(factory = { frame.view }, modifier = modifier)
}

/** The web view and what's said to it. */
@SuppressLint("SetJavaScriptEnabled")
private class MilkFrame(context: Context) {
    var onFailed: () -> Unit = {}
    private var ready = false
    private var wanted: String? = null
    private var wantedId: String? = null
    private val assets = context.assets

    val view: WebView = WebView(context).apply {
        setBackgroundColor(Color.BLACK)
        settings.javaScriptEnabled = true
        settings.allowFileAccess = false
        settings.allowContentAccess = false
        settings.domStorageEnabled = false
        settings.setSupportZoom(false)
        isVerticalScrollBarEnabled = false
        isHorizontalScrollBarEnabled = false
        webViewClient = object : WebViewClient() {
            override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse =
                serve(request)

            // The page never goes anywhere else.
            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest) = true
        }
        addJavascriptInterface(Bridge(), "djinnApp")
        loadUrl("https://$HOST/milkdrop.html")
    }

    /** The app's own copy of the frame's files; anything else is refused. */
    private fun serve(request: WebResourceRequest): WebResourceResponse {
        val url = request.url
        val path = url.path.orEmpty().removePrefix("/")
        val type = when {
            path.endsWith(".html") -> "text/html"
            path.endsWith(".js") -> "text/javascript"
            else -> null
        }
        if (url.scheme == "https" && url.host == HOST && type != null && ".." !in path) {
            try {
                return WebResourceResponse(type, "utf-8", assets.open("milkdrop/$path"))
            } catch (_: IOException) {
                // Not there: refused below.
            }
        }
        return WebResourceResponse("text/plain", "utf-8", 404, "Not here", emptyMap(), ByteArrayInputStream(ByteArray(0)))
    }

    /** Called by the page, on a thread of its own. */
    private inner class Bridge {
        @JavascriptInterface
        fun say(json: String) {
            val said = runCatching { kotlinx.serialization.json.Json.parseToJsonElement(json).jsonObject }.getOrNull() ?: return
            when (said["milk"]?.jsonPrimitive?.content) {
                "ready" -> view.post {
                    ready = true
                    wanted?.let(::send)
                }
                "failed" -> view.post {
                    if (said["id"]?.jsonPrimitive?.content == wantedId) onFailed()
                }
            }
        }
    }

    fun show(id: String, text: String?, textures: Map<String, String>) {
        val message = buildJsonObject {
            put("milk", "preset")
            put("id", id)
            if (text != null) put("text", text)
            put("blend", if (wanted == null) 0.0 else BLEND_SECONDS)
            putJsonObject("textures") { textures.forEach { (sampler, file) -> put(sampler, JsonPrimitive(file)) } }
        }.toString()
        wanted = message
        wantedId = id
        if (ready) send(message)
    }

    private val text = StringBuilder(8192)

    /** What's heard now, as the screens' levels feed gives it. */
    fun hear(frame: SoundFrame?, gain: Float) {
        if (!ready) return
        val b = text
        b.setLength(0)
        b.append("{\"milk\":\"sound\",\"gain\":").append(gain)
        if (frame == null) {
            b.append(",\"pcm\":null,\"levels\":null}")
        } else {
            b.append(",\"pcm\":\"").append(Base64.encodeToString(frame.pcm, Base64.NO_WRAP)).append('"')
            b.append(",\"levels\":{\"b\":[")
            // 24 bands, as the server's levels have.
            for (i in 0 until 24) {
                if (i > 0) b.append(',')
                b.append(level((frame.bands[i * 2] + frame.bands[i * 2 + 1]) / 2))
            }
            b.append("],\"f\":[")
            for (i in 0 until 96) {
                if (i > 0) b.append(',')
                val at = i * (BANDS - 1) / 95f
                val low = at.toInt().coerceAtMost(BANDS - 2)
                val part = at - low
                b.append(level(frame.bands[low] * (1 - part) + frame.bands[low + 1] * part))
            }
            b.append("],\"l\":[")
            wave(frame.left)
            b.append("],\"r\":[")
            wave(frame.right)
            b.append("],\"v\":[").append(level(frame.loudLeft)).append(',').append(level(frame.loudRight)).append("]}}")
        }
        view.evaluateJavascript("window.milk&&milk(${b})", null)
    }

    private fun level(value: Float) = (value.coerceIn(0f, 1f) * 255).toInt()

    /** 128 points of a side's wave, 0 to 255 (128 is silence). */
    private fun wave(side: FloatArray) {
        val step = WAVE_POINTS / 128
        for (i in 0 until 128) {
            if (i > 0) text.append(',')
            text.append(((side[i * step].coerceIn(-1f, 1f) + 1f) * 127.5f).toInt())
        }
    }

    private fun send(message: String) {
        view.evaluateJavascript("window.milk&&milk($message)", null)
    }

    fun close() {
        view.removeJavascriptInterface("djinnApp")
        view.destroy()
    }
}
