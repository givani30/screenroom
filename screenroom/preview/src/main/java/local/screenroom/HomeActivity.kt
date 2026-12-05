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
import org.json.JSONArray
import org.json.JSONObject

class HomeActivity : GpuiInputActivity() {
    private val preferences by lazy { getSharedPreferences("screenroom", MODE_PRIVATE) }
    private val appIcons = LruCache<String, String>(48)
    private external fun nativeHomeRequested()
    private external fun nativePackagesChanged()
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

    private fun openActivity(intent: Intent) {
        try {
            startActivity(intent)
        } catch (error: ActivityNotFoundException) {
            Log.w("ScreenroomRust", "Activity unavailable", error)
        }
    }
}
