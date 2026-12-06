package local.screenroom

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.Build
import android.os.Bundle
import dev.gpui.mobile.GpuiInputActivity

/**
 * NativeActivity control. The renderer attaches to the activity window's
 * buffer queue, exactly as before the SurfaceView preview existed; all
 * host-side JNI methods live in [RustHost], shared with the opt-in
 * [SurfaceHomeActivity].
 */
class HomeActivity : GpuiInputActivity() {
    private val rustHost by lazy { RustHost(this) }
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

    fun requestedGraphicsBackend(): String = rustHost.requestedGraphicsBackend()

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

    fun readTrending(): String = rustHost.readTrending()

    fun saveTmdbToken(token: String): Boolean = rustHost.saveTmdbToken(token)

    fun saveTrending(payload: String) = rustHost.saveTrending(payload)

    fun readCatalogMatches(): String = rustHost.readCatalogMatches()

    fun saveCatalogMatches(payload: String) = rustHost.saveCatalogMatches(payload)

    fun openStremio(kind: String, imdbId: String) = rustHost.openStremio(kind, imdbId)

    fun artworkCacheDir(): String = rustHost.artworkCacheDir()

    fun loadContentArtwork(value: String): ByteArray? = rustHost.loadContentArtwork(value)

    fun requestListingsPermission() = rustHost.requestListingsPermission()

    fun launchListing(packageId: String, link: String) = rustHost.launchListing(packageId, link)

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, results: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, results)
        if (requestCode == LISTINGS_REQUEST) nativeListingsChanged()
    }

    private companion object {
        const val LISTINGS_REQUEST = 100
    }
}
