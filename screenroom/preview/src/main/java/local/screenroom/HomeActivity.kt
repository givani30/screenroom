package local.screenroom

import android.content.ActivityNotFoundException
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.drawable.Drawable
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.util.Base64
import android.util.Log
import android.util.LruCache
import dev.gpui.mobile.GpuiInputActivity
import java.io.ByteArrayOutputStream
import java.util.Locale
import org.json.JSONArray
import org.json.JSONObject

class HomeActivity : GpuiInputActivity() {
    private val preferences by lazy { getSharedPreferences("screenroom", MODE_PRIVATE) }
    private val sources by lazy { SourceStore(this) }
    private data class AppArtwork(val encoded: String, val banner: Boolean)
    private val appArtwork = object : LruCache<String, AppArtwork>(3 * 1024 * 1024) {
        override fun sizeOf(key: String, value: AppArtwork): Int = value.encoded.length
    }
    private external fun nativeHomeRequested()
    private external fun nativePackagesChanged()
    private external fun nativeListingsChanged()
    private val packageReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (intent.action == Intent.ACTION_PACKAGE_REMOVED &&
                intent.getBooleanExtra(Intent.EXTRA_REPLACING, false)) return
            nativePackagesChanged()
        }
    }

    @Suppress("DEPRECATION")
    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        val filter = IntentFilter().apply {
            addAction(Intent.ACTION_PACKAGE_ADDED)
            addAction(Intent.ACTION_PACKAGE_REMOVED)
            addAction(Intent.ACTION_PACKAGE_CHANGED)
            addDataScheme("package")
        }
        if (Build.VERSION.SDK_INT >= 33) registerReceiver(packageReceiver, filter, RECEIVER_NOT_EXPORTED)
        else registerReceiver(packageReceiver, filter)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        nativeHomeRequested()
    }

    override fun onDestroy() {
        unregisterReceiver(packageReceiver)
        super.onDestroy()
    }

    fun accessibilityHost(): android.view.View? =
        findViewById<android.view.ViewGroup>(android.R.id.content)?.getChildAt(0)

    fun requestedGraphicsBackend(): String = BuildConfig.GRAPHICS_BACKEND

    fun launcherSnapshot(): String {
        val query = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LEANBACK_LAUNCHER)
        val apps = packageManager.queryIntentActivities(query, 0)
            .filter { it.activityInfo.packageName != packageName }
            .distinctBy { it.activityInfo.packageName }
            .sortedBy { it.loadLabel(packageManager).toString().lowercase() }
            .mapIndexed { index, entry ->
                val info = entry.activityInfo
                val artwork = if (index < 48) loadAppArtwork(info) else null
                JSONObject()
                    .put("id", info.packageName)
                    .put("label", entry.loadLabel(packageManager).toString())
                    .put("artwork", artwork?.encoded)
                    .put("banner", artwork?.banner ?: false)
            }
        val favorites = preferences.getString("pins", null)?.split(',')?.filter { it.isNotEmpty() }
        return JSONObject().put("apps", JSONArray(apps))
            .put("settings", launcherSettings())
            .put("favorites", favorites?.let { JSONArray(it) } ?: JSONObject.NULL)
            .toString()
    }

    private fun loadAppArtwork(info: android.content.pm.ActivityInfo): AppArtwork? {
        return runCatching {
            val updated = packageManager.getPackageInfo(info.packageName, 0).lastUpdateTime
            val key = "${info.packageName}/${info.name}/$updated/${resources.configuration.densityDpi}"
            appArtwork.get(key) ?: run {
                val component = ComponentName(info.packageName, info.name)
                val banner = runCatching { packageManager.getActivityBanner(component) }.getOrNull()
                    ?: runCatching { packageManager.getApplicationBanner(info.packageName) }.getOrNull()
                val encoded = banner?.let { runCatching { encodeAppArtwork(it, true) }.getOrNull() }
                    ?: encodeAppArtwork(info.loadIcon(packageManager), false)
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

    private fun launcherSettings() = JSONObject()
        .put("compactUi", preferences.getBoolean("compactUi", false))
        .put("clock24", preferences.getBoolean("clock24", true))
        .put("glow", preferences.getBoolean("glow", true))
        .put("hiddenRows", JSONArray(preferences.getStringSet("hiddenRows", emptySet()).orEmpty()))
        .put("discoveryRowOrder", JSONArray(preferences.getString("discoveryRowOrder", "").orEmpty().split('|')))

    fun saveLauncherSettings(payload: String) {
        val settings = JSONObject(payload)
        val hidden = settings.getJSONArray("hiddenRows")
        val order = settings.getJSONArray("discoveryRowOrder")
        preferences.edit()
            .putBoolean("compactUi", settings.getBoolean("compactUi"))
            .putBoolean("clock24", settings.getBoolean("clock24"))
            .putBoolean("glow", settings.getBoolean("glow"))
            .putStringSet("hiddenRows", (0 until hidden.length()).map(hidden::getString).toSet())
            .putString("discoveryRowOrder", (0 until order.length()).joinToString("|") { order.getString(it) })
            .apply()
    }

    fun chooseHome() = runOnUiThread {
        val manager = getSystemService(android.app.role.RoleManager::class.java)
        if (!manager.isRoleAvailable(android.app.role.RoleManager.ROLE_HOME) ||
            !openActivity(manager.createRequestRoleIntent(android.app.role.RoleManager.ROLE_HOME))) {
            openActivity(Intent(android.provider.Settings.ACTION_HOME_SETTINGS))
        }
    }

    fun homeStatus(): String {
        val home = packageManager
            .resolveActivity(Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME), 0)
            ?.activityInfo?.applicationInfo?.loadLabel(packageManager)?.toString()
        val services = Settings.Secure.getString(contentResolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES)
            .orEmpty().split(':')
        return JSONObject()
            .put("home", home ?: JSONObject.NULL)
            .put("overlay", Settings.canDrawOverlays(this))
            .put("accessibility", services.any { it.startsWith("$packageName/") })
            .put("projectivy", services.any { it.startsWith("com.spocky.projengmenu/") })
            .toString()
    }

    fun openOverlaySettings() = runOnUiThread {
        openActivity(Intent(android.provider.Settings.ACTION_MANAGE_OVERLAY_PERMISSION, android.net.Uri.parse("package:$packageName")))
    }

    fun openAccessibilitySettings() = runOnUiThread {
        openActivity(Intent(android.provider.Settings.ACTION_ACCESSIBILITY_SETTINGS))
    }

    fun saveFavorites(ids: String) {
        preferences.edit().putString("pins", ids).apply()
    }

    fun launchApp(id: String) = runOnUiThread {
        val intent = packageManager.getLeanbackLaunchIntentForPackage(id) ?: return@runOnUiThread
        openActivity(intent)
    }

    fun openSystemSettings() = runOnUiThread {
        openActivity(Intent(Settings.ACTION_SETTINGS))
    }

    fun tvListingsSnapshot(): String {
        val cache = getSharedPreferences("media-cache-v1", MODE_PRIVATE)
        if (checkSelfPermission(TvListings.PERMISSION) != android.content.pm.PackageManager.PERMISSION_GRANTED) {
            cache.edit().remove("listings").apply()
            return JSONObject().put("denied", true).toString()
        }
        val snapshot = try {
            TvListings(contentResolver).snapshot()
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

    fun jellyfinSettings(): String {
        val deviceId = Settings.Secure.getString(contentResolver, Settings.Secure.ANDROID_ID) ?: ""
        val credentials = sources.jellyfin()
        return JSONObject()
            .put("device_id", deviceId)
            .put("address", sources.read("jellyfin"))
            .put("user", credentials?.user)
            .put("token", credentials?.token)
            .put("resume", credentials?.resume)
            .toString()
    }

    fun saveJellyfin(payload: String): Boolean {
        val value = JSONObject(payload)
        return sources.saveJellyfin(value.getString("address"), value.getString("user"), value.getString("token"))
    }

    fun saveJellyfinResume(payload: String) {
        val value = JSONObject(payload)
        sources.saveResume(value.getString("address"), value.getString("user"), value.getString("resume"))
    }

    fun disconnectJellyfin(): Boolean = sources.disconnectJellyfin()

    fun launchJellyfin(itemId: String) = runOnUiThread {
        val packageId = "org.jellyfin.androidtv"
        val target = Intent(Intent.ACTION_VIEW)
            .setClassName(packageId, "org.jellyfin.androidtv.ui.startup.StartupActivity")
            .putExtra("ItemId", itemId)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        if (!openActivity(target)) launchApp(packageId)
    }

    fun catalogOptions(): String = JSONObject()
        .put("token", sources.secret("tmdbToken").ifBlank { BuildConfig.TMDB_ACCESS_TOKEN })
        .put("language", Locale.getDefault().toLanguageTag())
        .put("trending", getSharedPreferences("tmdb-rust-v1", MODE_PRIVATE).getString("trending", null))
        .toString()

    fun saveTmdbToken(token: String): Boolean = runCatching {
        if (token.isNotEmpty() && !token.matches(Regex("[A-Za-z0-9._-]{1,2048}"))) {
            return false
        }
        if (!sources.saveSecret("tmdbToken", token)) return false
        getSharedPreferences("tmdb-rust-v1", MODE_PRIVATE).edit().clear().apply()
        true
    }.getOrDefault(false)

    fun saveTrending(payload: String) {
        getSharedPreferences("tmdb-rust-v1", MODE_PRIVATE).edit().putString("trending", payload).apply()
    }

    fun readCatalogMatches(): String =
        getSharedPreferences("tmdb-rust-v1", MODE_PRIVATE).getString("matches", "").orEmpty()

    fun saveCatalogMatches(payload: String) {
        getSharedPreferences("tmdb-rust-v1", MODE_PRIVATE).edit().putString("matches", payload).apply()
    }

    fun openStremio(kind: String, imdbId: String) = runOnUiThread {
        if (!imdbId.matches(Regex("tt[0-9]+"))) return@runOnUiThread
        val path = when (kind) {
            "movie" -> "movie/$imdbId/$imdbId"
            "tv" -> "series/$imdbId"
            else -> return@runOnUiThread
        }
        val intent = Intent(Intent.ACTION_VIEW, android.net.Uri.parse("stremio:///detail/$path"))
            .setPackage("com.stremio.one").addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        openActivity(intent)
    }

    fun artworkCacheDir(): String = cacheDir.resolve("rust-artwork-v1").absolutePath

    fun loadContentArtwork(value: String): ByteArray? {
        val uri = android.net.Uri.parse(value)
        if (uri.scheme != "content") return null
        return runCatching {
            contentResolver.openInputStream(uri)?.use { input ->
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

    fun requestListingsPermission() = runOnUiThread {
        requestPermissions(arrayOf(TvListings.PERMISSION), LISTINGS_REQUEST)
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, results: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, results)
        if (requestCode == LISTINGS_REQUEST) nativeListingsChanged()
    }

    fun launchListing(packageId: String, link: String) = runOnUiThread {
        val target = TvListings.launchIntent(packageId, link)
        if (target == null || !openActivity(target)) launchApp(packageId)
    }

    private fun openActivity(intent: Intent): Boolean {
        return try {
            startActivity(intent)
            true
        } catch (error: ActivityNotFoundException) {
            Log.w("ScreenroomRust", "Activity unavailable", error)
            false
        } catch (error: SecurityException) {
            Log.w("ScreenroomRust", "Activity launch denied", error)
            false
        }
    }

    private companion object {
        const val LISTINGS_REQUEST = 100
    }
}
