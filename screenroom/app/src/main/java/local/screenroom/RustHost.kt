package local.screenroom

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ComponentName
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.drawable.Drawable
import android.util.Base64
import android.util.LruCache
import java.io.FileOutputStream
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.io.ByteArrayOutputStream
import java.util.Locale
import org.json.JSONArray
import org.json.JSONObject

/**
 * Host-side methods the Rust launcher calls over JNI for [HomeActivity].
 */
class RustHost(private val activity: Activity) {
    private val preferences by lazy {
        activity.getSharedPreferences("screenroom", Activity.MODE_PRIVATE)
    }

    private data class AppArtwork(val encoded: String, val banner: Boolean)

    private val appArtwork = object : LruCache<String, AppArtwork>(3 * 1024 * 1024) {
        override fun sizeOf(key: String, value: AppArtwork): Int = value.encoded.length
    }

    fun requestedGraphicsBackend(): String = preferences.getString("graphicsBackend", null)
        ?: BuildConfig.GRAPHICS_BACKEND

    private val libraryFile by lazy { java.io.File(activity.filesDir, "screenroom-library-v1.json") }

    fun librarySnapshot(): String = runCatching { libraryFile.readText() }.getOrDefault("{}")

    fun saveLibrarySnapshot(payload: String) {
        runCatching {
            val temp = java.io.File.createTempFile("screenroom-library", ".tmp", activity.filesDir)
            FileOutputStream(temp).use { stream ->
                stream.write(payload.toByteArray(Charsets.UTF_8))
                stream.fd.sync()
            }
            try {
                Files.move(
                    temp.toPath(),
                    libraryFile.toPath(),
                    StandardCopyOption.ATOMIC_MOVE,
                    StandardCopyOption.REPLACE_EXISTING,
                )
            } catch (_: java.nio.file.AtomicMoveNotSupportedException) {
                if (!temp.renameTo(libraryFile)) {
                    temp.delete()
                    error("Could not replace the library snapshot")
                }
            }
        }.onFailure { error ->
            android.util.Log.e("Screenroom", "Could not save library snapshot", error)
        }
    }

    fun launcherSnapshot(): String {
        val rawPins = preferences.getString("pins", null)
        val favoritesList = rawPins?.split(',')?.filter { it.isNotEmpty() }
        val favoriteSet = favoritesList?.toSet().orEmpty()
        val query = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LEANBACK_LAUNCHER)
        val apps = activity.packageManager.queryIntentActivities(query, 0)
            .filter { it.activityInfo.packageName != activity.packageName }
            .distinctBy { it.activityInfo.packageName }
            .sortedBy { it.loadLabel(activity.packageManager).toString().lowercase() }
            .mapIndexed { index, entry ->
                val info = entry.activityInfo
                val artwork = if (index < 48 || info.packageName in favoriteSet) {
                    loadAppArtwork(info)
                } else {
                    null
                }
                JSONObject()
                    .put("id", info.packageName)
                    .put("label", entry.loadLabel(activity.packageManager).toString())
                    .put("artwork", artwork?.encoded)
                    .put("banner", artwork?.banner ?: false)
            }
        return JSONObject().put("apps", JSONArray(apps))
            .put("settings", launcherSettings())
            .put("favorites", favoritesList?.let { JSONArray(it) } ?: JSONObject.NULL)
            .toString()
    }

    private fun loadAppArtwork(info: android.content.pm.ActivityInfo): AppArtwork? {
        return runCatching {
            val updated = activity.packageManager.getPackageInfo(info.packageName, 0).lastUpdateTime
            val key = "${info.packageName}/${info.name}/$updated/${activity.resources.configuration.densityDpi}"
            appArtwork.get(key) ?: run {
                val component = ComponentName(info.packageName, info.name)
                val banner = runCatching { activity.packageManager.getActivityBanner(component) }.getOrNull()
                    ?: runCatching { activity.packageManager.getApplicationBanner(info.packageName) }.getOrNull()
                val encoded = banner?.let { runCatching { encodeAppArtwork(it, true) }.getOrNull() }
                    ?: encodeAppArtwork(info.loadIcon(activity.packageManager), false)
                appArtwork.put(key, encoded)
                encoded
            }
        }.getOrNull()
    }

    private fun encodeAppArtwork(drawable: Drawable, banner: Boolean): AppArtwork {
        val width = if (banner) 256 else 96
        val height = if (banner) 144 else 96
        val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        try {
            val canvas = Canvas(bitmap)
            if (banner) canvas.drawColor(0xff181d26.toInt())
            val image = drawable.mutate()
            val sourceWidth = image.intrinsicWidth.coerceAtLeast(1)
            val sourceHeight = image.intrinsicHeight.coerceAtLeast(1)
            val scale = minOf(width.toFloat() / sourceWidth, height.toFloat() / sourceHeight)
            val drawnWidth = (sourceWidth * scale).toInt().coerceIn(1, width)
            val drawnHeight = (sourceHeight * scale).toInt().coerceIn(1, height)
            val left = (width - drawnWidth) / 2
            val top = (height - drawnHeight) / 2
            image.setBounds(left, top, left + drawnWidth, top + drawnHeight)
            image.draw(canvas)
            return ByteArrayOutputStream().use { buffer ->
                val format = if (banner) Bitmap.CompressFormat.JPEG else Bitmap.CompressFormat.PNG
                check(bitmap.compress(format, 88, buffer))
                AppArtwork(Base64.encodeToString(buffer.toByteArray(), Base64.NO_WRAP), banner)
            }
        } finally {
            bitmap.recycle()
        }
    }

    private fun hasExistingPreferences(): Boolean =
        preferences.contains("rows") ||
            preferences.contains("pins") ||
            preferences.contains("wallpaper") ||
            preferences.contains("hiddenRows")

    private fun launcherSettings() = JSONObject()
        .put("compactUi", preferences.getBoolean("compactUi", false))
        .put("clock24", preferences.getBoolean("clock24", true))
        .put("glow", preferences.getBoolean("glow", true))
        .put("reduceMotion", preferences.getBoolean("reduceMotion", false))
        .put("graphicsBackend", preferences.getString("graphicsBackend", BuildConfig.GRAPHICS_BACKEND))
        .put("mediaCacheBytes", mediaCacheSize())
        .put(
            "mediaCacheMaxBytes",
            preferences.getLong("mediaCacheMaxBytes", DEFAULT_MEDIA_CACHE_MAX_BYTES),
        )
        .put("wallpaper", preferences.getString("wallpaper", "earth") ?: "earth")
        .put(
            "completedOnboarding",
            preferences.getBoolean("completedOnboarding", hasExistingPreferences()),
        )
        .apply {
            preferences.getString("rows", null)?.let { raw ->
                runCatching { JSONArray(raw) }.getOrNull()?.let { put("rows", it) }
            }
            preferences.getString("preferredInitialRow", null)?.let { put("preferredInitialRow", it) }
        }
        .put("rowsSchemaVersion", preferences.getInt("rowsSchemaVersion", 1))
        .apply {
            // Legacy row keys only matter until the migrated schema version
            // has been persisted; afterwards the `rows` array is the source of truth.
            if (preferences.getInt("rowsSchemaVersion", 1) < ROWS_SCHEMA_VERSION) {
                put("hiddenRows", JSONArray(preferences.getStringSet("hiddenRows", emptySet()).orEmpty()))
                put(
                    "discoveryRowOrder",
                    JSONArray(preferences.getString("discoveryRowOrder", "").orEmpty().split('|')),
                )
            }
        }
        .put("hiddenListings", JSONObject(preferences.getString("hiddenListings", "{}") ?: "{}"))

    fun saveLauncherSettings(payload: String) {
        val settings = JSONObject(payload)
        val schemaVersion = settings.optInt("rowsSchemaVersion", 1)
        val hidden = if (schemaVersion < ROWS_SCHEMA_VERSION) settings.optJSONArray("hiddenRows") else null
        val order = if (schemaVersion < ROWS_SCHEMA_VERSION) settings.optJSONArray("discoveryRowOrder") else null
        val rows = settings.optJSONArray("rows")
        val hiddenListings = settings.optJSONObject("hiddenListings")?.toString() ?: "{}"
        val editor = preferences.edit()
            .putBoolean("compactUi", settings.getBoolean("compactUi"))
            .putBoolean("clock24", settings.getBoolean("clock24"))
            .putBoolean("glow", settings.getBoolean("glow"))
            .putBoolean("reduceMotion", settings.optBoolean("reduceMotion", false))
            .putBoolean("completedOnboarding", settings.optBoolean("completedOnboarding", true))
            .putString("graphicsBackend", settings.optString("graphicsBackend", BuildConfig.GRAPHICS_BACKEND))
            .putLong(
                "mediaCacheMaxBytes",
                if (settings.has("mediaCacheMaxBytes") && !settings.isNull("mediaCacheMaxBytes"))
                    settings.optLong("mediaCacheMaxBytes", DEFAULT_MEDIA_CACHE_MAX_BYTES)
                else DEFAULT_MEDIA_CACHE_MAX_BYTES,
            )
            .putString("wallpaper", settings.optString("wallpaper", "earth"))
            .putString("hiddenListings", hiddenListings)
            .putInt("rowsSchemaVersion", schemaVersion)
        if (rows != null) {
            editor.putString("rows", rows.toString())
        }
        if (settings.has("preferredInitialRow") && !settings.isNull("preferredInitialRow")) {
            editor.putString("preferredInitialRow", settings.optString("preferredInitialRow"))
        } else {
            editor.remove("preferredInitialRow")
        }
        if (hidden != null) {
            editor.putStringSet("hiddenRows", (0 until hidden.length()).map(hidden::getString).toSet())
        }
        if (order != null) {
            editor.putString("discoveryRowOrder", (0 until order.length()).map(order::getString).joinToString("|"))
        }
        editor.apply()
    }

    fun chooseHome() = activity.runOnUiThread {
        val manager = activity.getSystemService(android.app.role.RoleManager::class.java)
        if (!manager.isRoleAvailable(android.app.role.RoleManager.ROLE_HOME) ||
            !openActivity(manager.createRequestRoleIntent(android.app.role.RoleManager.ROLE_HOME))) {
            openActivity(Intent(android.provider.Settings.ACTION_HOME_SETTINGS))
        }
    }

    fun homeStatus(): String {
        val home = activity.packageManager
            .resolveActivity(Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME), 0)
            ?.activityInfo?.applicationInfo?.loadLabel(activity.packageManager)?.toString()
        val services = android.provider.Settings.Secure.getString(
            activity.contentResolver, android.provider.Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES)
            .orEmpty().split(':')
        return JSONObject()
            .put("home", home ?: JSONObject.NULL)
            .put("overlay", android.provider.Settings.canDrawOverlays(activity))
            .put("accessibility", services.any { it.startsWith("${activity.packageName}/") })
            .toString()
    }

    fun openOverlaySettings() = activity.runOnUiThread {
        openActivity(Intent(android.provider.Settings.ACTION_MANAGE_OVERLAY_PERMISSION,
            android.net.Uri.parse("package:${activity.packageName}")))
    }

    fun openAccessibilitySettings() = activity.runOnUiThread {
        openActivity(Intent(android.provider.Settings.ACTION_ACCESSIBILITY_SETTINGS))
    }

    fun saveFavorites(ids: String) {
        preferences.edit().putString("pins", ids).apply()
    }

    fun launchApp(id: String) = activity.runOnUiThread {
        val intent = activity.packageManager.getLeanbackLaunchIntentForPackage(id) ?: return@runOnUiThread
        openActivity(intent)
    }

    fun openSystemSettings() = activity.runOnUiThread {
        openActivity(Intent(android.provider.Settings.ACTION_SETTINGS))
    }

    fun tvListingsSnapshot(): String {
        val cache = activity.getSharedPreferences("media-cache-v1", Activity.MODE_PRIVATE)
        if (activity.checkSelfPermission(TvListings.PERMISSION) != android.content.pm.PackageManager.PERMISSION_GRANTED) {
            cache.edit().remove("listings").apply()
            return JSONObject().put("denied", true).toString()
        }
        val snapshot = try {
            TvListings(activity.contentResolver).snapshot()
        } catch (_: RuntimeException) {
            return cache.getString("listings", null) ?: "{}"
        }
        if (JSONObject(snapshot).optBoolean("denied")) {
            cache.edit().remove("listings").apply()
        } else {
            cache.edit().putString("listings", snapshot).apply()
        }
        return snapshot
    }

    fun catalogOptions(): String = JSONObject()
        .put("token", BuildConfig.TMDB_ACCESS_TOKEN)
        .put("language", Locale.getDefault().toLanguageTag())
        .toString()

    fun readCatalogMatches(): String =
        activity.getSharedPreferences("tmdb-rust-v1", Activity.MODE_PRIVATE).getString("matches", null).orEmpty()

    fun saveCatalogMatches(payload: String) {
        activity.getSharedPreferences("tmdb-rust-v1", Activity.MODE_PRIVATE).edit()
            .putString("matches", payload).apply()
    }

    fun openStremio(kind: String, imdbId: String) = activity.runOnUiThread {
        if (!imdbId.matches(Regex("tt[0-9]+"))) return@runOnUiThread
        val stremioInstalled = runCatching {
            activity.packageManager.getPackageInfo("com.stremio.one", 0)
        }.isSuccess
        if (!stremioInstalled) return@runOnUiThread
        val path = when (kind) {
            "movie" -> "movie/$imdbId"
            "tv" -> "series/$imdbId"
            else -> return@runOnUiThread
        }
        val intent = Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse("stremio:///detail/$path"))
            .setPackage("com.stremio.one").addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        openActivity(intent)
    }

    fun launchTrailer(youtubeKey: String) = activity.runOnUiThread {
        if (!youtubeKey.matches(Regex("[A-Za-z0-9_-]{11}"))) return@runOnUiThread
        val uri = android.net.Uri.parse("https://www.youtube.com/watch?v=$youtubeKey")
        val packages = listOf(
            "org.smarttube.stable",
            "org.smarttube.beta",
            "com.google.android.youtube.tv",
        )
        for (packageId in packages) {
            val installed = runCatching {
                activity.packageManager.getPackageInfo(packageId, 0)
            }.isSuccess
            if (installed && openActivity(Intent(Intent.ACTION_VIEW, uri).setPackage(packageId)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))) return@runOnUiThread
        }
        // Let Android offer an installed browser or video handler as a final fallback.
        openActivity(Intent(Intent.ACTION_VIEW, uri).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    fun artworkCacheDir(): String = activity.cacheDir.resolve("rust-artwork-v1").absolutePath

    fun tmdbCacheDir(): String = activity.cacheDir.resolve("rust-tmdb-v1").absolutePath

    fun mediaCacheSize(): Long {
        val directoryBytes = listOf("rust-artwork-v1", "rust-tmdb-v1").sumOf { name ->
            val directory = activity.cacheDir.resolve(name)
            if (directory.exists()) directory.walkTopDown().filter { it.isFile }.sumOf { it.length() } else 0L
        }
        val preferencesBytes = listOf("tmdb-rust-v1", "media-cache-v1").sumOf { name ->
            java.io.File(activity.applicationInfo.dataDir, "shared_prefs/$name.xml").length()
        }
        return directoryBytes + preferencesBytes
    }

    fun clearMediaCache(): Boolean {
        var cleared = true
        listOf("rust-artwork-v1", "rust-tmdb-v1").forEach { name ->
            val directory = activity.cacheDir.resolve(name)
            if (directory.exists() && !directory.deleteRecursively()) {
                android.util.Log.w("Screenroom", "Could not fully clear cache directory $name")
                cleared = false
            }
        }
        val preferencesCleared = activity.getSharedPreferences("tmdb-rust-v1", Activity.MODE_PRIVATE).edit()
            .remove("matches").remove("trending").commit()
        val listingsCleared = activity.getSharedPreferences("media-cache-v1", Activity.MODE_PRIVATE).edit()
            .remove("listings").commit()
        appArtwork.evictAll()
        return cleared && preferencesCleared && listingsCleared
    }

    fun loadAssetBytes(path: String): ByteArray? {
        if (path.isBlank() || path.contains("..")) return null
        return runCatching {
            activity.assets.open(path).use { it.readBytes() }
        }.getOrNull()
    }

    fun loadContentArtwork(value: String): ByteArray? {
        val uri = android.net.Uri.parse(value)
        if (uri.scheme != "content") return null
        return runCatching {
            activity.contentResolver.openInputStream(uri)?.use { input ->
                val output = ByteArrayOutputStream()
                val chunk = ByteArray(8192)
                val limit = 6 * 1024 * 1024
                while (true) {
                    val count = input.read(chunk)
                    if (count < 0) break
                    if (count > limit - output.size()) return null
                    output.write(chunk, 0, count)
                }
                output.toByteArray()
            }
        }.getOrNull()
    }

    fun requestListingsPermission() = activity.runOnUiThread {
        activity.requestPermissions(arrayOf(TvListings.PERMISSION), LISTINGS_REQUEST)
    }

    fun launchListing(packageId: String, link: String) = activity.runOnUiThread {
        val target = TvListings.launchIntent(packageId, link)
        if (target == null || !openActivity(target)) launchApp(packageId)
    }

    fun openActivity(intent: Intent): Boolean {
        return try {
            activity.startActivity(intent)
            true
        } catch (error: ActivityNotFoundException) {
            android.util.Log.w("ScreenroomRust", "Activity unavailable", error)
            false
        } catch (error: SecurityException) {
            android.util.Log.w("ScreenroomRust", "Activity launch denied", error)
            false
        }
    }

    companion object {
        const val LISTINGS_REQUEST = 100

        /** Schema version of the persisted `rows` array; see `screenroom-core/src/rows.rs`. */
        const val ROWS_SCHEMA_VERSION = 2

        /** Default artwork disk-cache bound; mirrors `screenroom_core::cache_policy`. */
        const val DEFAULT_MEDIA_CACHE_MAX_BYTES: Long = 48L * 1024 * 1024
    }
}
