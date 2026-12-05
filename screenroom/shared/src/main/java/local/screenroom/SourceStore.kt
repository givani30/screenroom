package local.screenroom

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

internal class SourceStore(context: Context) {
    private val prefs = context.getSharedPreferences("sources", Context.MODE_PRIVATE)

    fun read(key: String): String = prefs.getString(key, "").orEmpty()

    fun write(key: String, value: String) {
        prefs.edit().putString(key, value.trim()).apply()
    }

    fun jellyfin(): JellyfinCredentials? {
        val values = prefs.all
        val address = values["jellyfin"] as? String ?: return null
        val user = values["jellyUser"] as? String ?: return null
        val encrypted = values["jellyToken"] as? String ?: return null
        if (address.isBlank() || user.isBlank() || encrypted.isBlank()) return null
        return JellyfinCredentials(address, user, decrypt(encrypted), values["jellyResumeV1"] as? String)
    }

    fun saveJellyfin(address: String, user: String, token: String): Boolean = synchronized(prefs) {
        require(address.isNotBlank() && user.isNotBlank() && token.isNotBlank())
        val encrypted = encrypt(token)
        prefs.edit().putString("jellyfin", address.trim()).putString("jellyUser", user.trim())
            .putString("jellyToken", encrypted).remove("jellyResumeV1").commit()
    }

    fun disconnectJellyfin(): Boolean = synchronized(prefs) {
        prefs.edit().putString("jellyToken", "").remove("jellyResumeV1").commit()
    }

    fun saveResume(address: String, user: String, payload: String) = synchronized(prefs) {
        val current = prefs.all
        if (current["jellyfin"] == address && current["jellyUser"] == user &&
            (current["jellyToken"] as? String)?.isNotBlank() == true) {
            prefs.edit().putString("jellyResumeV1", payload).apply()
        }
    }

    fun secret(key: String): String {
        val encrypted = read(key)
        if (encrypted.isEmpty()) return ""
        return runCatching { decrypt(encrypted) }.getOrDefault("")
    }

    fun saveSecret(key: String, value: String): Boolean {
        return prefs.edit().putString(key, if (value.isBlank()) "" else encrypt(value)).commit()
    }

    private fun tokenKey(create: Boolean): SecretKey {
        // Serialize first-use key creation across activity instances within this process.
        synchronized(keyLock) {
            val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
            val key = store.getKey(KEY_ALIAS, null) as? SecretKey
            if (key != null) return key
            check(create) { "The Screenroom credentials key is unavailable" }
            return KeyGenerator.getInstance("AES", "AndroidKeyStore").run {
                init(KeyGenParameterSpec.Builder(
                    KEY_ALIAS,
                    KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
                ).setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build())
                generateKey()
            }
        }
    }

    private fun encrypt(value: String): String = Cipher.getInstance("AES/GCM/NoPadding").run {
        init(Cipher.ENCRYPT_MODE, tokenKey(create = true))
        val encrypted = Base64.encodeToString(doFinal(value.toByteArray()), Base64.NO_WRAP)
        Base64.encodeToString(iv, Base64.NO_WRAP) + ":" + encrypted
    }

    private fun decrypt(value: String): String {
        val fields = value.split(':', limit = 2)
        require(fields.size == 2) { "Invalid Screenroom credentials format" }
        return Cipher.getInstance("AES/GCM/NoPadding").run {
            val iv = Base64.decode(fields[0], Base64.NO_WRAP)
            init(Cipher.DECRYPT_MODE, tokenKey(create = false), GCMParameterSpec(128, iv))
            String(doFinal(Base64.decode(fields[1], Base64.NO_WRAP)))
        }
    }

    companion object {
        private const val KEY_ALIAS = "screenroom-sources"
        private val keyLock = Any()
    }
}

internal class JellyfinCredentials(val address: String, val user: String, val token: String, val resume: String?)
