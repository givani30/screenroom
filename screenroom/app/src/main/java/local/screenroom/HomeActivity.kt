package local.screenroom

import android.content.ActivityNotFoundException
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.Uri
import android.os.Build
import android.os.Bundle
import dev.gpui.mobile.GpuiInputActivity
import java.io.ByteArrayOutputStream
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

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
    private external fun nativeBackupExportFinished(success: Boolean)
    private external fun nativeBackupImportPayload(payload: String?)
    private var pendingAllApps = false
    private var pendingBackupExport: String? = null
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

    /**
     * Stores the serialized backup document and opens the SAF create-document
     * picker. The outcome is reported to Rust through
     * [nativeBackupExportFinished] once the write finishes (or fails).
     */
    fun beginBackupExport(payload: String) = runOnUiThread {
        pendingBackupExport = payload
        val fileName = "screenroom-backup-" +
            SimpleDateFormat("yyyyMMdd-HHmmss", Locale.US).format(Date()) + ".json"
        val intent = Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = "application/json"
            putExtra(Intent.EXTRA_TITLE, fileName)
        }
        if (!openActivityForResult(intent, BACKUP_EXPORT_REQUEST)) {
            pendingBackupExport = null
            nativeBackupExportFinished(false)
        }
    }

    /** Opens the SAF open-document picker for a backup JSON file. */
    fun beginBackupImport() = runOnUiThread {
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = "application/json"
        }
        if (!openActivityForResult(intent, BACKUP_IMPORT_REQUEST)) {
            nativeBackupImportPayload(null)
        }
    }

    private fun openActivityForResult(intent: Intent, requestCode: Int): Boolean = try {
        startActivityForResult(intent, requestCode)
        true
    } catch (error: ActivityNotFoundException) {
        android.util.Log.w("Screenroom", "No activity handles the backup picker", error)
        false
    }

    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        when (requestCode) {
            BACKUP_EXPORT_REQUEST -> {
                val payload = pendingBackupExport
                pendingBackupExport = null
                val uri = if (resultCode == RESULT_OK) data?.data else null
                val written = uri != null && payload != null && runCatching {
                    contentResolver.openOutputStream(uri)?.use { output ->
                        output.write(payload.toByteArray(Charsets.UTF_8))
                        output.flush()
                    } ?: error("No output stream for $uri")
                }.isSuccess
                nativeBackupExportFinished(written)
            }
            BACKUP_IMPORT_REQUEST -> {
                val uri = if (resultCode == RESULT_OK) data?.data else null
                nativeBackupImportPayload(uri?.let(::readBackupPayload))
            }
        }
    }

    /** Reads the picked document with a size cap so a huge file cannot hang the UI. */
    private fun readBackupPayload(uri: Uri): String? = runCatching {
        contentResolver.openInputStream(uri)?.use { input ->
            val buffer = ByteArrayOutputStream()
            val chunk = ByteArray(8192)
            while (true) {
                val count = input.read(chunk)
                if (count < 0) break
                if (buffer.size() + count > MAX_BACKUP_BYTES) return null
                buffer.write(chunk, 0, count)
            }
            buffer.toString("UTF-8")
        }
    }.getOrNull()

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, results: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, results)
        if (requestCode == RustHost.LISTINGS_REQUEST) nativeListingsChanged()
    }

    companion object {
        private const val BACKUP_EXPORT_REQUEST = 101
        private const val BACKUP_IMPORT_REQUEST = 102
        private const val MAX_BACKUP_BYTES = 16 * 1024 * 1024
    }
}
