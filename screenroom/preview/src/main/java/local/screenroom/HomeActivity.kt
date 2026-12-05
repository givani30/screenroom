package local.screenroom

import android.content.ActivityNotFoundException
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Bitmap
import android.graphics.Canvas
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
    private val appIcons = LruCache<String, String>(48)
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

    fun launcherSnapshot(): String {
        val query = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LEANBACK_LAUNCHER)
        val apps = packageManager.queryIntentActivities(query, 0)
            .filter { it.activityInfo.packageName != packageName }
            .distinctBy { it.activityInfo.packageName }
            .sortedBy { it.loadLabel(packageManager).toString().lowercase() }
            .mapIndexed { index, entry ->
                val info = entry.activityInfo
                JSONObject()
                    .put("id", info.packageName)
                    .put("label", entry.loadLabel(packageManager).toString())
                    .put("icon", if (index < 48) loadAppIcon(info) else null)
            }
        val favorites = preferences.getString("pins", null)?.split(',')?.filter { it.isNotEmpty() }
        return JSONObject().put("apps", JSONArray(apps))
            .put("favorites", favorites?.let { JSONArray(it) } ?: JSONObject.NULL)
            .toString()
    }

    private fun loadAppIcon(info: android.content.pm.ActivityInfo): String? {
        return runCatching {
            val updated = packageManager.getPackageInfo(info.packageName, 0).lastUpdateTime
            val key = "${info.packageName}/${info.name}/$updated/${resources.configuration.densityDpi}"
            appIcons.get(key) ?: run {
                val bitmap = Bitmap.createBitmap(96, 96, Bitmap.Config.ARGB_8888)
                try {
                    val icon = info.loadIcon(packageManager).mutate()
                    icon.setBounds(0, 0, bitmap.width, bitmap.height)
                    icon.draw(Canvas(bitmap))
                    val encoded = ByteArrayOutputStream().use { buffer ->
                        check(bitmap.compress(Bitmap.CompressFormat.PNG, 100, buffer))
                        Base64.encodeToString(buffer.toByteArray(), Base64.NO_WRAP)
                    }
                    appIcons.put(key, encoded)
                    encoded
                } finally {
                    bitmap.recycle()
                }
            }
        }.getOrNull()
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

    fun tvListingsSnapshot(): String = TvListings(contentResolver).snapshot()

    fun jellyfinSettings(): String {
        val deviceId = Settings.Secure.getString(contentResolver, Settings.Secure.ANDROID_ID) ?: ""
        val credentials = sources.jellyfin()
        return JSONObject()
            .put("device_id", deviceId)
            .put("address", sources.read("jellyfin"))
            .put("user", credentials?.user)
            .put("token", credentials?.token)
            .toString()
    }

    fun saveJellyfin(payload: String): Boolean {
        val value = JSONObject(payload)
        return sources.saveJellyfin(value.getString("address"), value.getString("user"), value.getString("token"))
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
        .put("token", BuildConfig.TMDB_ACCESS_TOKEN)
        .put("language", Locale.getDefault().toLanguageTag())
        .put("trending", getSharedPreferences("tmdb-rust-v1", MODE_PRIVATE).getString("trending", null))
        .toString()

    fun saveTrending(payload: String) {
        getSharedPreferences("tmdb-rust-v1", MODE_PRIVATE).edit().putString("trending", payload).apply()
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
