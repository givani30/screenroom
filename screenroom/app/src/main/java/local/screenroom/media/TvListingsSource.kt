package local.screenroom

import android.content.Context
import android.media.tv.TvContract
import android.net.Uri

internal class TvListingsSource(private val context: Context) {
    fun load(): List<MediaCard> {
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
                val programType = row.value("type")?.toIntOrNull()
                val catalogType = when (programType) {
                    TvContract.PreviewPrograms.TYPE_MOVIE -> "movie"
                    TvContract.PreviewPrograms.TYPE_TV_EPISODE,
                    TvContract.PreviewPrograms.TYPE_TV_SEASON,
                    TvContract.PreviewPrograms.TYPE_TV_SERIES -> "tv"
                    else -> null
                }
                val year = if (programType == TvContract.PreviewPrograms.TYPE_MOVIE ||
                    programType == TvContract.PreviewPrograms.TYPE_TV_SERIES) {
                    row.value("release_date")?.take(4)?.toIntOrNull()
                } else null
                items += MediaCard(key, pkg, source, title, poster ?: thumbnail,
                    row.value("short_description"), row.value("intent_uri"), if (watched) played else null,
                    if (watched) position / duration else null, heroArtwork = (highResolution + wide).distinct(),
                    catalogType = catalogType, releaseYear = year)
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
}
