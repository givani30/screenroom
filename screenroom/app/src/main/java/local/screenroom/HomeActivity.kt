package local.screenroom

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.Build
import android.os.Bundle
import dev.gpui.mobile.GpuiInputActivity

/**
 * NativeActivity host for the Screenroom Rust preview. All host-side JNI
 * methods live in [RustHost].
 */
class HomeActivity : GpuiInputActivity() {
    private val rustHost by lazy { RustHost(this) }
    private external fun nativeHomeRequested()
    private external fun nativeAllAppsRequested()
    private external fun nativeSearchRequested()
    private external fun nativePackagesChanged()
    private external fun nativeListingsChanged()
    private var pendingAllApps = false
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
        if (isAllAppsIntent(intent)) pendingAllApps = true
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
        if (isAllAppsIntent(intent)) nativeAllAppsRequested() else nativeHomeRequested()
    }

    override fun onKeyDown(keyCode: Int, event: android.view.KeyEvent): Boolean {
        if (keyCode == android.view.KeyEvent.KEYCODE_SEARCH && event.repeatCount == 0) {
            nativeSearchRequested()
            return true
        }
        return super.onKeyDown(keyCode, event)
    }

    fun consumePendingAllApps(): Boolean {
        val pending = pendingAllApps
        pendingAllApps = false
        return pending
    }

    private fun isAllAppsIntent(intent: Intent?): Boolean =
        intent?.action == Intent.ACTION_ALL_APPS ||
            intent?.getBooleanExtra("open_apps", false) == true

    override fun onDestroy() {
        unregisterReceiver(packageReceiver)
        super.onDestroy()
    }

    fun accessibilityHost(): android.view.View? =
        findViewById<android.view.ViewGroup>(android.R.id.content)?.getChildAt(0)

    fun requestedGraphicsBackend(): String = rustHost.requestedGraphicsBackend()

    fun librarySnapshot(): String = rustHost.librarySnapshot()

    fun saveLibrarySnapshot(payload: String) = rustHost.saveLibrarySnapshot(payload)

    fun launcherSnapshot(): String = rustHost.launcherSnapshot()

    fun saveLauncherSettings(payload: String) = rustHost.saveLauncherSettings(payload)

    fun chooseHome() = rustHost.chooseHome()

    fun homeStatus(): String = rustHost.homeStatus()

    fun openOverlaySettings() = rustHost.openOverlaySettings()

    fun openAccessibilitySettings() = rustHost.openAccessibilitySettings()

    fun saveFavorites(ids: String) = rustHost.saveFavorites(ids)

    fun launchApp(id: String) = rustHost.launchApp(id)

    fun openSystemSettings() = rustHost.openSystemSettings()

    fun tvListingsSnapshot(): String = rustHost.tvListingsSnapshot()

    fun catalogOptions(): String = rustHost.catalogOptions()

    fun readCatalogMatches(): String = rustHost.readCatalogMatches()

    fun saveCatalogMatches(payload: String) = rustHost.saveCatalogMatches(payload)

    fun openStremio(kind: String, imdbId: String) = rustHost.openStremio(kind, imdbId)

    fun launchTrailer(youtubeKey: String) = rustHost.launchTrailer(youtubeKey)

    fun artworkCacheDir(): String = rustHost.artworkCacheDir()

    fun tmdbCacheDir(): String = rustHost.tmdbCacheDir()

    fun mediaCacheSize(): Long = rustHost.mediaCacheSize()

    fun clearMediaCache(): Boolean = rustHost.clearMediaCache()

    fun loadContentArtwork(value: String): ByteArray? = rustHost.loadContentArtwork(value)

    fun loadAssetBytes(path: String): ByteArray? = rustHost.loadAssetBytes(path)

    fun requestListingsPermission() = rustHost.requestListingsPermission()

    fun launchListing(packageId: String, link: String) = rustHost.launchListing(packageId, link)

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, results: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, results)
        if (requestCode == RustHost.LISTINGS_REQUEST) nativeListingsChanged()
    }
}
