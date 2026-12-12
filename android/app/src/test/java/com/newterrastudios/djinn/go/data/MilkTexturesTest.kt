package com.newterrastudios.djinn.go.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class MilkTexturesTest {
    @Test
    fun samplersNameTheTexturesAPresetWants() {
        val text = "ret = tex2D(sampler_fw_Clouds, uv) + tex2D(sampler_main, uv) + tex2D(sampler_rand02_tiled, uv)" +
            " + tex2D(sampler_rand00, uv) + tex2D(sampler_blur1, uv) + tex2D(sampler_djinn, uv) + tex2D(sampler_fw_Clouds, uv)"
        assertEquals(listOf("fw_Clouds", "rand02_tiled", "rand00"), texturesUsed(text))
    }

    @Test
    fun texturesAreFoundByNameOrAtRandom() {
        val names = listOf("Clouds", "tiled_rock", "tiled_sand", "stripes")
        assertEquals("Clouds", pickTexture("fw_clouds", names))
        assertNull(pickTexture("nosuch", names))
        assertTrue(pickTexture("rand02_tiled", names) in setOf("tiled_rock", "tiled_sand"))
        assertTrue(pickTexture("pc_rand00", names) in names)
        assertNull(pickTexture("rand01_nothing", names))
    }
}
