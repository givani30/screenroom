package local.screenroom

import android.app.Activity
import android.os.Build
import android.os.Bundle
import android.view.KeyEvent
import android.view.Surface
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter

/**
 * Opt-in SurfaceView host for the GPUI renderer. Renders on a separate
 * SurfaceFlinger layer instead of the NativeActivity window surface so the
 * compositor path can be A/B tested against [HomeActivity], which remains the
 * default entry point and the control. Launch explicitly with
 * `am start -n <pkg>/local.screenroom.SurfaceHomeActivity`.
 *
 * Rendering, lifecycle and input are routed through the process-lived render
 * thread of `gpui_mobile::android::host`; see the JNI exports in
 * `crates/screenroom-ui/src/android.rs`. Known preview gaps: the IME methods
 * are stubs (text input does not work) and Back never leaves the activity.
 */
class SurfaceHomeActivity : Activity() {
    private val rustHost by lazy { RustHost(this) }
    private lateinit var surfaceView: SurfaceView

    private external fun nativeHostStart()
    private external fun nativeSurfaceCreated(surface: Surface, scale: Float)
    private external fun nativeSurfaceDestroyed()
    private external fun nativeResumed()
    private external fun nativePaused()
    private external fun nativeKey(keyCode: Int, action: Int, metaState: Int)
    private external fun nativeIme(session: Long, kind: Int, text: String, start: Int, end: Int)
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

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        surfaceView = SurfaceView(this)
        surfaceView.holder.addCallback(object : SurfaceHolder.Callback {
            override fun surfaceCreated(holder: SurfaceHolder) {
                nativeSurfaceCreated(holder.surface, resources.displayMetrics.density)
            }

            override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
                nativeSurfaceCreated(holder.surface, resources.displayMetrics.density)
            }

            override fun surfaceDestroyed(holder: SurfaceHolder) {
                // Blocks (bounded) until the render thread released the surface.
                nativeSurfaceDestroyed()
            }
        })
        setContentView(surfaceView)
        val filter = IntentFilter().apply {
            addAction(Intent.ACTION_PACKAGE_ADDED)
            addAction(Intent.ACTION_PACKAGE_REMOVED)
            addAction(Intent.ACTION_PACKAGE_CHANGED)
            addDataScheme("package")
        }
        if (Build.VERSION.SDK_INT >= 33) registerReceiver(packageReceiver, filter, RECEIVER_NOT_EXPORTED)
        else registerReceiver(packageReceiver, filter)
        nativeHostStart()
    }

    override fun onResume() {
        super.onResume()
        nativeResumed()
    }

    override fun onPause() {
        nativePaused()
        super.onPause()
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

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        // Forward everything, including repeats; GPUI decides what a key means.
        nativeKey(event.keyCode, event.action, event.metaState)
        return true
    }

    fun accessibilityHost(): android.view.View? = surfaceView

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

    /** Mirrors `GpuiInputActivity`, but the IME proxy is not wired yet. */
    fun gpuiShowKeyboard(keyboardType: Int, session: Long) {
        android.util.Log.w("ScreenroomRust", "SurfaceHomeActivity: IME not wired (type=$keyboardType)")
    }

    fun gpuiHideKeyboard(session: Long) = Unit

    fun gpuiResetComposition(session: Long) = Unit

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, results: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, results)
        if (requestCode == LISTINGS_REQUEST) nativeListingsChanged()
    }

    private companion object {
        const val LISTINGS_REQUEST = 100

        init {
            System.loadLibrary("screenroom_ui")
        }
    }
}
