package com.newterrastudios.djinn.go.data

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Keeps sign-in tokens encrypted where they're saved, with a key Android's
 * keystore holds and never lets out, so a copy of the app's files alone
 * can't sign anyone in. A token saved before this is read as it was and
 * encrypted the next time the list is saved.
 */
internal object TokenSeal {
    private const val ALIAS = "djinn-go-tokens"
    private const val PREFIX = "k1:"
    private const val IV_BYTES = 12

    private fun key(): SecretKey? = runCatching {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(ALIAS, null) as? SecretKey) ?: KeyGenerator
            .getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
            .apply {
                init(
                    KeyGenParameterSpec.Builder(
                        ALIAS,
                        KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
                    )
                        .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                        .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                        .setKeySize(256)
                        .build(),
                )
            }
            .generateKey()
    }.getOrNull()

    /** The token as it's saved. Without a keystore (never on a phone) it stays as it is. */
    fun seal(token: String?): String? {
        if (token == null || token.startsWith(PREFIX)) return token
        val key = key() ?: return token
        return runCatching {
            val cipher = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.ENCRYPT_MODE, key) }
            val sealed = cipher.iv + cipher.doFinal(token.toByteArray())
            PREFIX + Base64.encodeToString(sealed, Base64.NO_WRAP)
        }.getOrDefault(token)
    }

    /** The token from what was saved; null if it can't be read (sign in again). */
    fun open(saved: String?): String? {
        if (saved == null || !saved.startsWith(PREFIX)) return saved
        val key = key() ?: return null
        return runCatching {
            val bytes = Base64.decode(saved.removePrefix(PREFIX), Base64.NO_WRAP)
            val cipher = Cipher.getInstance("AES/GCM/NoPadding").apply {
                init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, bytes, 0, IV_BYTES))
            }
            String(cipher.doFinal(bytes, IV_BYTES, bytes.size - IV_BYTES))
        }.getOrNull()
    }
}
