package local.screenroom

import android.content.ContentResolver
import android.content.Intent
import android.net.Uri
import org.json.JSONArray
import org.json.JSONObject

internal class TvListings(private val resolver: ContentResolver) {
    fun snapshot(): String {
        val channels = JSONObject()
        try {
            read("channel", setOf("_id", "display_name")).let { rows ->
                for (index in 0 until rows.length()) {
                    val row = rows.getJSONObject(index)
                    if (row.has("_id")) channels.put(row.getString("_id"), row.optString("display_name"))
                }
            }
        } catch (_: RuntimeException) {
            // Watch Next does not require channel names.
        }
        return try {
            JSONObject()
                .put("channels", channels)
                .put("previews", read("preview_program", programColumns))
                .put("watch_next", read(
                    "watch_next_program", programColumns, "watch_next_type = ?", arrayOf("0")
                ))
                .toString()
        } catch (_: SecurityException) {
            JSONObject().put("denied", true).toString()
        }
    }

    private fun read(
        table: String,
        columns: Set<String>,
        selection: String? = null,
        args: Array<String>? = null
    ): JSONArray {
        val uri = Uri.parse("content://android.media.tv/$table")
        val cursor = try {
            resolver.query(uri, columns.toTypedArray(), selection, args, null)
        } catch (error: RuntimeException) {
            if (error is SecurityException) throw error
            // OEM providers may omit optional columns or reject selection.
            resolver.query(uri, null, null, null, null)
        }
        val rows = JSONArray()
        checkNotNull(cursor).use { cursor ->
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
            "short_description", "intent_uri", "type", "release_date"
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
