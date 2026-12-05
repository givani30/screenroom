package local.screenroom

import android.content.Context
import android.os.SystemClock
import android.util.Base64
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import java.security.KeyStore

class MediaRepository(private val context: Context) {
    val cards = MutableStateFlow(emptyList<MediaCard>())
    val status = MutableStateFlow("Media sources have not been checked")
    private val prefs = context.getSharedPreferences("sources", Context.MODE_PRIVATE)
    private var snapshots = mutableMapOf<String, Pair<Long,List<MediaCard>>>()
    private val mutex = Mutex()
    private var lastRefresh: Long? = null
    val tmdb = TmdbClient(context)
    val trending = MutableStateFlow<Map<String, List<MediaCard>>>(emptyMap())

    private val trendingMutex = Mutex()
    private val trendingUpdated = mutableMapOf<String, Long>()

    suspend fun refreshTrending(force: Boolean) = trendingMutex.withLock {
        coroutineScope {
            listOf("movie", "tv").forEach { type ->
                launch {
                    val now = SystemClock.elapsedRealtime()
                    if (!force && trendingUpdated[type]?.let { now - it < 30 * 60_000 } == true) return@launch
                    if (type == "movie") {
                        val verified = tmdb.cachedTrendingMovies()
                        trending.update { it + (type to verified) }
                    }
                    val incoming = tmdb.trending(type, force)
                    if (incoming != null) {
                        trending.update { it + (type to incoming) }
                        trendingUpdated[type] = now
                    }
                }
            }
        }
    }
    var manualRequest = 0
    private val listings = TvListingsSource(context)
    private val jellyfin = JellyfinSource(
        android.provider.Settings.Secure.getString(context.contentResolver, android.provider.Settings.Secure.ANDROID_ID)
    )

    fun read(key: String): String = prefs.getString(key, "").orEmpty()
    fun save(key: String, value: String) { prefs.edit().putString(key, value.trim()).apply() }
    private fun tokenKey(): SecretKey {
        val keyStore = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        return keyStore.getKey("screenroom-sources", null) as? SecretKey ?: KeyGenerator.getInstance("AES","AndroidKeyStore").run {
            init(KeyGenParameterSpec.Builder("screenroom-sources", KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build())
            generateKey()
        }
    }
    fun secret(name: String): String {
        val fields = read(name).split(':', limit = 2)
        if (fields.size != 2) return ""
        return runCatching {
            Cipher.getInstance("AES/GCM/NoPadding").run {
                init(Cipher.DECRYPT_MODE, tokenKey(), GCMParameterSpec(128, Base64.decode(fields[0], Base64.NO_WRAP)))
                String(doFinal(Base64.decode(fields[1], Base64.NO_WRAP)))
            }
        }.getOrDefault("")
    }
    fun saveSecret(name: String, value: String) {
        if (value.isBlank()) { save(name, ""); return }
        Cipher.getInstance("AES/GCM/NoPadding").run {
            init(Cipher.ENCRYPT_MODE, tokenKey())
            val payload = doFinal(value.toByteArray())
            save(name, Base64.encodeToString(iv, Base64.NO_WRAP) + ":" + Base64.encodeToString(payload, Base64.NO_WRAP))
        }
    }

    suspend fun connectJellyfin(address: String, code: (String) -> Unit) {
        val base = address.trimEnd('/')
        val (user, token) = jellyfin.pair(base, code)
        withContext(Dispatchers.IO) {
            save("jellyfin", base)
            save("jellyUser", user)
            saveSecret("jellyToken", token)
        }
    }

    suspend fun refresh(force: Boolean) = mutex.withLock {
        val elapsed = SystemClock.elapsedRealtime()
        if (!force && lastRefresh?.let { elapsed - it < 300_000 } == true) return@withLock
        val providers = linkedMapOf<String, suspend () -> List<MediaCard>>("TV channels" to { withContext(Dispatchers.IO) { listings.load() } })
        if (read("jellyToken").isNotBlank()) providers["Jellyfin"] = {
            val token = withContext(Dispatchers.IO) { secret("jellyToken") }
            jellyfin.resume(read("jellyfin"), read("jellyUser"), token)
        }
        if (snapshots.keys.retainAll(providers.keys)) publishCards()
        val messages = providers.keys.associateWithTo(linkedMapOf()) { "$it · Updating" }

        coroutineScope {
            providers.forEach { (name, load) ->
                launch {
                    val result = try {
                        Result.success(load())
                    } catch (cancelled: CancellationException) {
                        throw cancelled
                    } catch (error: Exception) {
                        Result.failure(error)
                    }
                    result.getOrNull()?.let { snapshots[name] = System.currentTimeMillis() to it }
                    if (result.exceptionOrNull() is SecurityException) snapshots.remove(name)
                    val snapshot = snapshots[name]
                    val updated = snapshot?.let { java.text.DateFormat.getTimeInstance(java.text.DateFormat.SHORT).format(it.first) }
                    val message = if (result.isSuccess) "$name · ${snapshot?.second?.size ?: 0} items · Updated $updated"
                    else "$name · Unavailable" + (updated?.let { " · Last updated $it" } ?: "")
                    messages[name] = message
                    status.value = messages.values.joinToString("\n")
                    publishCards()
                    android.util.Log.i("ScreenroomFeeds", message)
                }
            }
        }
        lastRefresh = elapsed
    }

    private fun publishCards() {
        val all = snapshots.values.flatMap { it.second }
        cards.value = (all.filter { it.played != null }.sortedByDescending { it.played } + all.filter { it.played == null })
            .distinctBy { it.id }
    }

}
