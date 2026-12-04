package local.screenroom

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.SystemClock
import android.util.Base64
import android.util.LruCache
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.dp
import androidx.compose.foundation.Image
import androidx.compose.ui.res.painterResource
import androidx.tv.material3.Button
import androidx.tv.material3.Text
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import org.json.JSONArray
import org.json.JSONObject
import java.net.URL
import java.time.Instant
import java.text.Normalizer
import java.util.Locale
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import java.security.KeyStore

data class MediaCard(val id: String, val packageId: String, val source: String, val title: String,
    val artwork: String?, val description: String?, val link: String?, val played: Long? = null,
    val progress: Float? = null, val heroArtwork: List<String> = emptyList(), val artworkTitle: String = title) {
    fun launchIntent(): Intent? = runCatching {
        val uri = requireNotNull(link)
        val target = if (uri.contains("#Intent;")) Intent.parseUri(uri, Intent.URI_INTENT_SCHEME)
            else Intent(Intent.ACTION_VIEW, Uri.parse(uri))
        require(target.component == null || target.component?.packageName == packageId)
        require(target.data?.scheme !in listOf("file", "content", "javascript"))
        target.selector = null
        target.setPackage(packageId)
    }.getOrNull()
}

class Feeds(private val context: Context) {
    val cards = MutableStateFlow(emptyList<MediaCard>())
    val status = MutableStateFlow("Media sources have not been checked")
    private val prefs = context.getSharedPreferences("sources", Context.MODE_PRIVATE)
    private var snapshots = mutableMapOf<String, Pair<Long,List<MediaCard>>>()
    private val mutex = Mutex()
    private var lastRefresh: Long? = null
    private val tmdbArtwork = LruCache<String, String>(128)
    var manualRequest = 0
    private val clientHeader = "MediaBrowser Client=\"Screenroom\", Device=\"Android TV\", DeviceId=\"screenroom-${android.provider.Settings.Secure.getString(context.contentResolver, android.provider.Settings.Secure.ANDROID_ID)}\", Version=\"0.1\""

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

    private fun request(address: String, headers: Map<String,String> = emptyMap(), post: JSONObject? = null,
        timeoutMillis: Int = 6000): String {
        val url = URL(address)
        require(url.protocol == "https" && url.userInfo == null)
        val connection = url.openConnection() as javax.net.ssl.HttpsURLConnection
        try {
            connection.connectTimeout = timeoutMillis
            connection.readTimeout = timeoutMillis
            connection.instanceFollowRedirects = false
            headers.forEach(connection::setRequestProperty)
            if (post != null) {
                connection.requestMethod = "POST"
                connection.doOutput = true
                connection.setRequestProperty("Content-Type","application/json")
                connection.outputStream.use { it.write(post.toString().toByteArray()) }
            }
            check(connection.responseCode in 200..299)
            return connection.inputStream.bufferedReader().use { it.readText() }
        } finally { connection.disconnect() }
    }
    suspend fun findTmdbBackdrop(title: String): String? = withContext(Dispatchers.IO) {
        val token = BuildConfig.TMDB_ACCESS_TOKEN
        if (token.isBlank()) return@withContext null
        val normalized = normalizeTitle(title)
        if (normalized.isEmpty()) return@withContext null
        tmdbArtwork.get(normalized)?.let { return@withContext it.ifEmpty { null } }
        try {
            val url = "https://api.themoviedb.org/3/search/multi?include_adult=false&query=" + Uri.encode(title)
            val headers = mapOf("Authorization" to "Bearer $token", "Accept" to "application/json")
            val items = JSONObject(request(url, headers, timeoutMillis = 2500)).getJSONArray("results")
            val matches = items.objects().filter { item ->
                val names = when (item.optString("media_type")) {
                    "tv" -> listOf(item.optString("name"), item.optString("original_name"))
                    "movie" -> listOf(item.optString("title"), item.optString("original_title"))
                    else -> emptyList()
                }
                !item.optBoolean("adult") && names.any { normalizeTitle(it) == normalized }
            }.distinctBy { it.optString("media_type") to it.optInt("id") }
            val path = matches.singleOrNull()?.optString("backdrop_path").orEmpty()
            val artwork = path.takeIf { it.matches(Regex("/[a-zA-Z0-9]+\\.(jpg|png)")) }
                ?.let { "https://image.tmdb.org/t/p/w1280$it" }
            tmdbArtwork.put(normalized, artwork.orEmpty())
            android.util.Log.d("ScreenroomArtwork", if (artwork == null) "TMDB: no unique backdrop match" else "TMDB: backdrop matched")
            artwork
        } catch (_: java.io.IOException) {
            android.util.Log.d("ScreenroomArtwork", "TMDB: network unavailable")
            null
        } catch (_: org.json.JSONException) {
            android.util.Log.d("ScreenroomArtwork", "TMDB: invalid response")
            null
        } catch (_: IllegalStateException) {
            android.util.Log.d("ScreenroomArtwork", "TMDB: request rejected")
            null
        }
    }

    private fun normalizeTitle(title: String): String =
        Normalizer.normalize(title, Normalizer.Form.NFKC).lowercase(Locale.ROOT)
            .filter { it.isLetterOrDigit() }

    private fun jellyHeader(token: String = "") = mapOf("Authorization" to
        (clientHeader + if (token.isEmpty()) "" else ", Token=\"$token\""))
    suspend fun connectJellyfin(address: String, code: (String) -> Unit) = withContext(Dispatchers.IO) {
        val base = address.trimEnd('/')
        val initiation = JSONObject(request("$base/QuickConnect/Initiate", jellyHeader(), JSONObject()))
        val secret = initiation.getString("Secret")
        withContext(Dispatchers.Main) { code(initiation.getString("Code")) }
        repeat(36) {
            delay(5000)
            val state = JSONObject(request("$base/QuickConnect/Connect?secret=" + Uri.encode(secret), jellyHeader()))
            if (state.optBoolean("Authenticated")) {
                val auth = JSONObject(request("$base/Users/AuthenticateWithQuickConnect", jellyHeader(), JSONObject().put("Secret", secret)))
                save("jellyfin", base)
                save("jellyUser", auth.getJSONObject("User").getString("Id"))
                saveSecret("jellyToken", auth.getString("AccessToken"))
                return@withContext
            }
        }
        error("Quick Connect expired")
    }

    suspend fun refresh(force: Boolean) = mutex.withLock {
        val elapsed = SystemClock.elapsedRealtime()
        if (!force && lastRefresh?.let { elapsed - it < 300_000 } == true) return@withLock
        val providers = linkedMapOf<String, () -> List<MediaCard>>("TV channels" to ::channels)
        if (read("jellyToken").isNotBlank()) providers["Jellyfin"] = ::jellyfin
        if (snapshots.keys.retainAll(providers.keys)) publishCards()
        val messages = providers.keys.associateWithTo(linkedMapOf()) { "$it · Updating" }

        coroutineScope {
            providers.forEach { (name, load) ->
                launch {
                    val result = withContext(Dispatchers.IO) { runCatching(load) }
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

    private fun channels(): List<MediaCard> {
        val smart = mapOf("org.smarttube.stable" to "SmartTube", "org.smarttube.beta" to "SmartTube",
            "com.netflix.ninja" to "Netflix", "com.amazon.amazonvideo.livingroom" to "Prime Video",
            "com.crunchyroll.crunchyroid" to "Crunchyroll", "com.stremio.one" to "Stremio", "org.jellyfin.androidtv" to "Jellyfin",
            "com.google.android.youtube.tv" to "YouTube")
        val base = "content://android.media.tv/"
        fun readRows(table: String, consume: (android.database.Cursor) -> Unit) {
            context.contentResolver.query(Uri.parse(base + table), null, null, null, null)?.use { c ->
                while (c.moveToNext()) consume(c)
            }
        }
        fun android.database.Cursor.value(name: String) = getColumnIndex(name).takeIf { it >= 0 }?.let { getString(it) }
        val channelNames = mutableMapOf<String,String>()
        runCatching {
            readRows("channel") { entry ->
                val id = entry.value("_id") ?: return@readRows
                channelNames[id] = entry.value("display_name").orEmpty()
            }
        }
        val order = mutableMapOf<String,Int>()
        val items = mutableListOf<MediaCard>()
        listOf("preview_program","watch_next_program").forEach { table ->
            readRows(table) { row ->
                val pkg = row.value("package_name") ?: return@readRows
                val publisher = smart[pkg] ?: return@readRows
                val title = row.value("title") ?: return@readRows
                val watched = table == "watch_next_program"
                val channel = channelNames[row.value("channel_id")].orEmpty()
                if (!watched && !(publisher == "SmartTube" && channel.equals("Recommended", true)) &&
                    !(publisher == "Stremio" && channel.equals("Continue Watching", true))) return@readRows
                val source = if (watched || channel.isBlank() || channel.equals(publisher, true)) publisher else "$publisher · $channel"
                val played = row.value("last_engagement_time_utc_millis")?.toLongOrNull()?.takeIf { it > 0 }
                val position = row.value("last_playback_position_millis")?.toFloatOrNull() ?: 0f
                val duration = row.value("duration_millis")?.toFloatOrNull() ?: 0f
                if (watched && (played == null || position <= 0 || duration <= position || row.value("watch_next_type") != "0")) return@readRows
                val key = "tv:$pkg:$table:${row.value("_id")}"
                order[key] = row.value("weight")?.toIntOrNull() ?: 0
                val poster = row.value("poster_art_uri")
                val thumbnail = row.value("thumbnail_uri")
                val wideThumbnail = thumbnail?.takeIf { row.value("thumbnail_aspect_ratio") == "0" }
                val widePoster = poster?.takeIf { row.value("poster_art_aspect_ratio") == "0" }
                val wide = if (watched || channel.equals("Continue Watching", true)) {
                    listOfNotNull(widePoster, wideThumbnail, thumbnail)
                } else {
                    listOfNotNull(wideThumbnail, widePoster, thumbnail)
                }
                val highResolution = if (publisher == "SmartTube") {
                    listOfNotNull(thumbnail, poster).flatMap(::youtubeBackdrops)
                } else emptyList()
                items += MediaCard(key, pkg, source, title, poster ?: thumbnail,
                    row.value("short_description"), row.value("intent_uri"), if (watched) played else null,
                    if (watched) position / duration else null, heroArtwork = (highResolution + wide).distinct())
            }
        }
        android.util.Log.i("ScreenroomFeeds", items.groupingBy { it.source + if (it.played == null) " preview" else " resume" }
            .eachCount().entries.joinToString(" | ") { "${it.key}: ${it.value}" })
        return items.sortedByDescending { order[it.id] }
    }

    private fun youtubeBackdrops(thumbnail: String): List<String> {
        val uri = Uri.parse(thumbnail)
        if (uri.scheme != "https" || uri.host != "i.ytimg.com") return emptyList()
        val parts = uri.pathSegments
        if (parts.size != 3 || parts[0] !in listOf("vi", "vi_webp") ||
            !parts[1].matches(Regex("[a-zA-Z0-9_-]{11}"))) return emptyList()
        val base = "https://i.ytimg.com/vi/${parts[1]}"
        return listOf("$base/maxresdefault.jpg", "$base/hq720.jpg")
    }

    private fun jellyfin(): List<MediaCard> {
        val base = read("jellyfin")
        val user = Uri.encode(read("jellyUser"))
        val headers = jellyHeader(secret("jellyToken").also { check(it.isNotBlank()) })
        val resume = JSONObject(request("$base/Users/$user/Items/Resume?Limit=20&MediaTypes=Video&EnableImages=true&ImageTypeLimit=1",headers)).getJSONArray("Items")
        fun card(item: JSONObject): MediaCard? {
            val id = item.getString("Id")
            val data = item.optJSONObject("UserData")
            val date = data?.optString("LastPlayedDate")?.let { runCatching { Instant.parse(it).toEpochMilli() }.getOrNull() }
            val position = data?.optLong("PlaybackPositionTicks") ?: 0
            val duration = item.optLong("RunTimeTicks")
            if (date == null || position <= 0 || duration <= position || data.optBoolean("Played")) return null
            val series = item.optString("SeriesName")
            val name = listOf(series, item.getString("Name")).filter { it.isNotBlank() }.distinct().joinToString(" · ")
            val backdrops = listOfNotNull(
                item.optString("ParentBackdropItemId").takeIf {
                    it.isNotBlank() && it != "null" && (item.optJSONArray("ParentBackdropImageTags")?.length() ?: 0) > 0
                },
                id.takeIf { (item.optJSONArray("BackdropImageTags")?.length() ?: 0) > 0 }
            ).distinct().map { "$base/Items/${Uri.encode(it)}/Images/Backdrop/0?maxWidth=1280" }
            return MediaCard("jellyfin:$id","org.jellyfin.androidtv","Jellyfin",name,"$base/Items/$id/Images/Primary",
                item.optString("Overview"), Intent(Intent.ACTION_VIEW)
                    .setClassName("org.jellyfin.androidtv", "org.jellyfin.androidtv.ui.startup.StartupActivity")
                    .putExtra("ItemId", id).toUri(Intent.URI_INTENT_SCHEME), date, position.toFloat() / duration, heroArtwork = backdrops,
                artworkTitle = series.ifBlank { name })
        }
        return resume.objects().mapNotNull(::card)
    }

    private fun JSONArray.objects() = (0 until length()).mapNotNull(::optJSONObject)
}

@Composable
fun SourceFields(feeds: Feeds, refresh: () -> Unit) {
    var server by remember { mutableStateOf(feeds.read("jellyfin")) }
    var message by remember { mutableStateOf("") }
    val scope = rememberCoroutineScope()
    var pairing by remember { mutableStateOf(false) }

    Text("Jellyfin HTTPS server", color = Color.White)
    BasicTextField(
        value = server,
        onValueChange = { server = it },
        modifier = Modifier.width(420.dp).background(Color(0xff252a32)).padding(12.dp),
        singleLine = true,
        textStyle = TextStyle(color = Color.White),
        cursorBrush = SolidColor(Color.White)
    )
    Button(onClick = {
        scope.launch {
            pairing = true
            message = "Connecting to Jellyfin"
            try {
                feeds.connectJellyfin(server.trim()) { message = "Authorize Quick Connect code $it in Jellyfin" }
                message = "Jellyfin connected"
                refresh()
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                message = "Quick Connect unavailable or expired"
            } finally { pairing = false }
        }
    }, enabled = !pairing) { Text("Jellyfin Quick Connect") }
    Button(onClick = { feeds.saveSecret("jellyToken", ""); refresh() }) { Text("Disconnect Jellyfin") }
    if (message.isNotBlank()) Text(message, color = Color.White)
}


@Composable
fun ArtworkCredits() {
    Image(painterResource(R.drawable.tmdb_logo), "The Movie Database", Modifier.size(72.dp, 52.dp))
    Text("This product uses the TMDB API but is not endorsed or certified by TMDB.",
        modifier = Modifier.widthIn(max = 540.dp), color = Color(0xffaeb5c0))
}
