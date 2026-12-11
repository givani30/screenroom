package local.screenroom

import android.content.ContentResolver
import android.content.Intent
import android.net.Uri
import org.json.JSONArray
import org.json.JSONObject

internal class TvListings(private val resolver: ContentResolver) {
    fun snapshot(): String {
        val channels = JSONArray()
        try {
            read("channel", setOf("_id", "package_name", "internal_provider_id", "display_name", "browsable")).let { rows ->
                for (index in 0 until rows.length()) {
                    val row = rows.getJSONObject(index)
                    channels.put(row)
                }
            }
        } catch (_: RuntimeException) {
            // Watch Next does not require channel names.
        }
        return try {
            JSONObject()
                .put("channels", channels)
                .put("previews", readProgramTable("preview_program"))
                .put("watch_next", readProgramTable("watch_next_program"))
                .toString()
        } catch (_: SecurityException) {
            JSONObject().put("denied", true).toString()
        }
    }

    /**
     * OEM builds expose the TV program tables inconsistently; a missing table
     * throws a RuntimeException. Query each table in its own try block so one
     * failing query returns empty rows instead of dropping both.
     */
    private fun readProgramTable(table: String): JSONArray = try {
        read(table, programColumns)
    } catch (denied: SecurityException) {
        // Let permission failures reach the outer handler: if READ_TV_LISTINGS
        // is missing, both tables are unavailable and the snapshot is "denied".
        throw denied
    } catch (_: RuntimeException) {
        JSONArray()
    }

    private fun read(table: String, columns: Set<String>): JSONArray {
        val uri = Uri.parse("content://android.media.tv/$table")
        val rows = JSONArray()
        // OEM providers differ in their accepted projections and selections.
        // Read their default columns and let the shared Rust parser filter rows.
        checkNotNull(resolver.query(uri, null, null, null, null)).use { cursor ->
            val selected = cursor.columnNames.withIndex().filter { it.value in columns }
            while (cursor.moveToNext()) {
                val row = JSONObject()
                for ((index, name) in selected) {
                    if (!cursor.isNull(index)) row.put(name, cursor.getString(index))
                }
                rows.put(row)
            }
        }
        return rows
    }

    companion object {
        const val PERMISSION = "android.permission.READ_TV_LISTINGS"
        private val programColumns = setOf(
            "_id", "package_name", "title", "channel_id", "last_engagement_time_utc_millis",
            "last_playback_position_millis", "duration_millis", "watch_next_type", "weight",
            "poster_art_uri", "thumbnail_uri", "poster_art_aspect_ratio", "thumbnail_aspect_ratio",
            "short_description", "intent_uri", "type", "release_date",
            "season_display_number", "episode_display_number", "episode_title", "content_rating"
        )

        fun launchIntent(packageId: String, link: String): Intent? = runCatching {
            val intent = if (link.contains("#Intent;")) Intent.parseUri(link, Intent.URI_INTENT_SCHEME)
            else Intent(Intent.ACTION_VIEW, Uri.parse(link))
            require(intent.component == null || intent.component?.packageName == packageId)
            require(intent.data?.scheme?.lowercase() !in listOf("file", "content", "javascript"))
            intent.selector = null
            intent.setPackage(packageId).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }.getOrNull()
    }
}
