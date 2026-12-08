package com.newterrastudios.djinn.go.data

import android.util.Base64
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import java.io.File
import java.io.IOException
import java.security.MessageDigest

/** A file the server says to keep, and its version (`milkdrop.rs` `Kept`). */
@Serializable
data class MilkKept(val name: String, val version: String)

/** The MilkDrop presets installed on the server and the textures they use. */
@Serializable
data class MilkList(val presets: List<MilkKept> = emptyList(), val textures: List<MilkKept> = emptyList())

/** What's kept here: each preset's and texture's version. */
@Serializable
private data class KeptMilk(
    val presets: Map<String, String> = emptyMap(),
    val textures: Map<String, String> = emptyMap(),
)

/**
 * Copies of the MilkDrop presets installed on the server (Admin > Visualizers)
 * and the textures they draw with, for this account's server, kept so they
 * draw away from it too. Brought in line with the server at each contact.
 */
class MilkStore(filesDir: File, private val api: GoApi, server: String) {
    private val folder = File(filesDir, "milkdrop/" + hashOf(server))
    private val presetDir = File(folder, "presets")
    private val textureDir = File(folder, "textures")
    private val keptFile = File(folder, "kept.json")
    private val json = Json { ignoreUnknownKeys = true }
    private val syncing = Mutex()

    private val _presets = MutableStateFlow(read().presets.keys.sorted())

    /** The installed presets kept here, by name. */
    val presets: StateFlow<List<String>> = _presets

    private fun read(): KeptMilk =
        runCatching { json.decodeFromString<KeptMilk>(keptFile.readText()) }.getOrDefault(KeptMilk())

    private fun write(kept: KeptMilk) {
        folder.mkdirs()
        val partial = File(folder, "kept.json.part")
        partial.writeText(json.encodeToString(KeptMilk.serializer(), kept))
        partial.renameTo(keptFile)
    }

    /** Fetches what's new or changed and removes what the server dropped. */
    suspend fun sync() = syncing.withLock {
        withContext(Dispatchers.IO) {
            val list = try {
                api.milkdrop()
            } catch (_: IOException) {
                // An older server or no contact: the copies stay as they are.
                return@withContext
            }
            presetDir.mkdirs()
            textureDir.mkdirs()
            var kept = read()
            val presetNames = list.presets.map { it.name }.toSet()
            val textureNames = list.textures.map { it.name }.toSet()
            kept.presets.keys.filter { it !in presetNames }.forEach { File(presetDir, "$it.milk").delete() }
            kept.textures.keys.filter { it !in textureNames }.forEach { File(textureDir, it).delete() }
            kept = KeptMilk(kept.presets.filterKeys { it in presetNames }, kept.textures.filterKeys { it in textureNames })
            write(kept)
            for (preset in list.presets) {
                if (!plainName(preset.name) || kept.presets[preset.name] == preset.version) continue
                val bytes = try {
                    api.bytes("/api/go/milkdrop/" + pathPart(preset.name))
                } catch (_: IOException) {
                    continue
                }
                save(File(presetDir, "${preset.name}.milk"), bytes)
                kept = kept.copy(presets = kept.presets + (preset.name to preset.version))
                write(kept)
            }
            for (texture in list.textures) {
                if (!plainName(texture.name) || kept.textures[texture.name] == texture.version) continue
                val bytes = try {
                    api.bytes("/api/go/milkdrop-textures/" + pathPart(texture.name))
                } catch (_: IOException) {
                    continue
                }
                save(File(textureDir, texture.name), bytes)
                kept = kept.copy(textures = kept.textures + (texture.name to texture.version))
                write(kept)
            }
            _presets.value = kept.presets.keys.sorted()
        }
    }

    private fun save(file: File, bytes: ByteArray) {
        val partial = File(file.parentFile, ".${file.name}.part")
        partial.writeBytes(bytes)
        partial.renameTo(file)
    }

    /** A kept preset's text. */
    fun text(name: String): String? =
        if (plainName(name)) runCatching { File(presetDir, "$name.milk").readText() }.getOrNull() else null

    /**
     * The textures a preset draws with, by sampler name, as base64 text for
     * the MilkDrop frame. Random ones are picked afresh each time; ones with
     * no texture kept are left out (the frame draws clouds).
     */
    fun texturesFor(text: String): Map<String, String> {
        val samplers = texturesUsed(text)
        if (samplers.isEmpty()) return emptyMap()
        val names = read().textures.keys.toList()
        val out = mutableMapOf<String, String>()
        for (sampler in samplers) {
            val name = pickTexture(sampler, names) ?: continue
            val bytes = runCatching { File(textureDir, name).readBytes() }.getOrNull() ?: continue
            out[sampler] = Base64.encodeToString(bytes, Base64.NO_WRAP)
        }
        return out
    }

    companion object {
        private fun hashOf(server: String) = MessageDigest.getInstance("MD5").digest(server.toByteArray())
            .joinToString("") { "%02x".format(it) }

        private fun plainName(name: String) =
            name.isNotEmpty() && !name.startsWith('.') && '/' !in name && '\\' !in name

        private fun pathPart(name: String): String = java.net.URLEncoder.encode(name, "UTF-8").replace("+", "%20")
    }
}

/** Samplers every preset has (`milkdrop.rs` `BUILT_IN_SAMPLERS`). */
private val BUILT_IN_SAMPLERS = setOf(
    "main", "fw_main", "fc_main", "pw_main", "pc_main", "blur1", "blur2", "blur3", "noise_lq",
    "noise_lq_lite", "noise_mq", "noise_hq", "pw_noise_lq", "noisevol_lq", "noisevol_hq", "djinn",
)

/** The textures a preset's shaders read, by sampler name (as `milkVisual.ts`). */
fun texturesUsed(text: String): List<String> =
    Regex("sampler_([A-Za-z0-9_]+)").findAll(text).map { it.groupValues[1] }
        .filter { it.lowercase() !in BUILT_IN_SAMPLERS }
        .distinct()
        .toList()

/**
 * The texture a sampler asks for among `names`: one by name (any case, a
 * `fw_`-style prefix dropped), or for `rand00` any, for `rand02_tiled` any
 * whose name starts so.
 */
fun pickTexture(sampler: String, names: List<String>): String? {
    val plain = sampler.lowercase().replace(Regex("^(fw|fc|pw|pc)_"), "")
    val random = Regex("^rand\\d\\d(?:_(.+))?$").find(plain)
    if (random == null) return names.firstOrNull { it.lowercase() == plain }
    val start = random.groupValues[1]
    return names.filter { it.lowercase().startsWith(start) }.randomOrNull()
}
