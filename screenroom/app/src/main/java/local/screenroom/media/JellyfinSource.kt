package local.screenroom

import android.content.Intent
import android.net.Uri
import kotlinx.coroutines.delay
import org.json.JSONArray
import org.json.JSONObject
import java.time.Instant

internal class JellyfinSource(deviceId: String?) {
    private val clientHeader = "MediaBrowser Client=\"Screenroom\", Device=\"Android TV\", DeviceId=\"screenroom-$deviceId\", Version=\"0.1\""

    private fun jellyHeader(token: String = "") = mapOf("Authorization" to
        (clientHeader + if (token.isEmpty()) "" else ", Token=\"$token\""))
    suspend fun pair(address: String, code: (String) -> Unit): Pair<String, String> {
        val initiation = JSONObject(request("$address/QuickConnect/Initiate", jellyHeader(), JSONObject()))
        val secret = initiation.getString("Secret")
        code(initiation.getString("Code"))
        repeat(36) {
            delay(5000)
            val state = JSONObject(request("$address/QuickConnect/Connect?secret=" + Uri.encode(secret), jellyHeader()))
            if (state.optBoolean("Authenticated")) {
                val auth = JSONObject(request("$address/Users/AuthenticateWithQuickConnect", jellyHeader(), JSONObject().put("Secret", secret)))
                return auth.getJSONObject("User").getString("Id") to auth.getString("AccessToken")
            }
        }
        error("Quick Connect expired")
    }

    suspend fun resume(base: String, userId: String, token: String): List<MediaCard> {
        val user = Uri.encode(userId)
        val headers = jellyHeader(token.also { check(it.isNotBlank()) })
        val resume = JSONObject(request("$base/Users/$user/Items/Resume?Limit=20&MediaTypes=Video&EnableImages=true&ImageTypeLimit=1&Fields=ProviderIds",headers)).getJSONArray("Items")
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
            val type = when (item.optString("Type")) {
                "Movie" -> "movie"
                "Episode", "Series" -> "tv"
                else -> null
            }
            // Episode provider IDs and production year describe the episode, not its series.
            val metadata = item.takeUnless { it.optString("Type") == "Episode" }
            val ids = metadata?.optJSONObject("ProviderIds")
            return MediaCard("jellyfin:$id","org.jellyfin.androidtv","Jellyfin",name,"$base/Items/$id/Images/Primary",
                item.optString("Overview"), Intent(Intent.ACTION_VIEW)
                    .setClassName("org.jellyfin.androidtv", "org.jellyfin.androidtv.ui.startup.StartupActivity")
                    .putExtra("ItemId", id).toUri(Intent.URI_INTENT_SCHEME), date, position.toFloat() / duration, heroArtwork = backdrops,
                artworkTitle = series.ifBlank { name }, catalogType = type,
                releaseYear = metadata?.optInt("ProductionYear")?.takeIf { it > 0 },
                tmdbId = ids?.optInt("Tmdb")?.takeIf { it > 0 },
                imdbId = ids?.optString("Imdb")?.takeIf { it.matches(Regex("tt[0-9]+")) })
        }
        return resume.objects().mapNotNull(::card)
    }

    private fun JSONArray.objects() = (0 until length()).mapNotNull(::optJSONObject)
}

