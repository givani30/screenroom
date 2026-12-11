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
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.Executors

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
    private external fun nativeBackupExportFinished(status: Int)
    private external fun nativeBackupImportFinished(status: Int, payload: String?)
    private var pendingAllApps = false

    /**
     * Staged backup document for the pending SAF export. The full JSON can
     * reach [MAX_BACKUP_BYTES] (16 MB) while Binder transactions cap near
     * 1 MB, so the payload lives in a private temp file under [cacheDir]
     * and only its path travels through the saved-instance-state Bundle.
     */
    private var pendingBackupExportFile: File? = null

    /**
     * Single-threaded executor for SAF backup I/O. ContentResolver reads and
     * writes can block for seconds on slow cloud providers, so they must not
     * run on the UI thread (jank / ANR risk).
     */
    private val backupIo = Executors.newSingleThreadExecutor()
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
        // Survive activity recreation while the SAF export picker is open
        // (low-RAM boxes may destroy the activity behind the picker): the
        // pending payload would otherwise be lost and the eventual picker
        // result would have nothing to write.
        // Restore the staged export across activity recreation while the
        // SAF picker is open (low-RAM boxes may destroy the activity behind
        // the picker): the pending payload would otherwise be lost and the
        // eventual picker result would have nothing to write.
        if (state?.getBoolean(PENDING_BACKUP_EXPORT, false) == true) {
            state.getString(PENDING_BACKUP_EXPORT_PATH)?.let { path ->
                val file = File(path)
                if (file.isFile) pendingBackupExportFile = file
            }
        }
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
        // Stop the backup I/O thread once queued work drains; otherwise it
        // leaks across activity recreations (configuration changes,
        // background/foreground cycles). shutdownNow would interrupt an
        // in-flight OutputStream write mid-flush and leave a truncated
        // backup file, so drain instead of interrupting.
        backupIo.shutdown()
        // A finished activity can no longer receive the picker result, so
        // its staged export would only linger in cache.
        if (isFinishing) pendingBackupExportFile?.delete()
        super.onDestroy()
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        pendingBackupExportFile?.let { file ->
            outState.putBoolean(PENDING_BACKUP_EXPORT, true)
            outState.putString(PENDING_BACKUP_EXPORT_PATH, file.absolutePath)
        }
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
        // Stage the document in a private cacheDir temp file so nothing
        // larger than a path crosses a Binder transaction (the Bundle
        // caps near 1 MB while backups reach 16 MB).
        val file = File(cacheDir, PENDING_BACKUP_EXPORT_FILE)
        val staged = runCatching {
            file.parentFile?.mkdirs()
            file.writeText(payload, Charsets.UTF_8)
        }.isSuccess
        if (!staged) {
            file.delete()
            nativeBackupExportFinished(BACKUP_STATUS_IO_FAILED)
            return@runOnUiThread
        }
        pendingBackupExportFile = file
        val fileName = "screenroom-backup-" +
            SimpleDateFormat("yyyyMMdd-HHmmss", Locale.US).format(Date()) + ".json"
        val intent = Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = "application/json"
            putExtra(Intent.EXTRA_TITLE, fileName)
        }
        if (openActivityForResult(intent, BACKUP_EXPORT_REQUEST) == PickerLaunch.NoPicker) {
            pendingBackupExportFile = null
            file.delete()
            nativeBackupExportFinished(BACKUP_STATUS_NO_PICKER)
        }
    }

    /** Opens the SAF open-document picker for a backup JSON file. */
    fun beginBackupImport() = runOnUiThread {
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            // Some pickers (USB/FAT32 providers) tag .json files as
            // octet-stream or text/plain, which an application/json filter
            // grays out; */* plus EXTRA_MIME_TYPES keeps them selectable.
            type = "*/*"
            putExtra(
                Intent.EXTRA_MIME_TYPES,
                arrayOf("application/json", "application/octet-stream", "text/plain"),
            )
        }
        if (openActivityForResult(intent, BACKUP_IMPORT_REQUEST) == PickerLaunch.NoPicker) {
            nativeBackupImportFinished(BACKUP_STATUS_NO_PICKER, null)
        }
    }

    /** Outcome of trying to open a SAF document picker. */
    private enum class PickerLaunch { Started, NoPicker }

    private fun openActivityForResult(intent: Intent, requestCode: Int): PickerLaunch = try {
        startActivityForResult(intent, requestCode)
        PickerLaunch.Started
    } catch (error: ActivityNotFoundException) {
        android.util.Log.w("Screenroom", "No activity handles the backup picker", error)
        PickerLaunch.NoPicker
    }

    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        when (requestCode) {
            BACKUP_EXPORT_REQUEST -> {
                val stagedFile = pendingBackupExportFile
                pendingBackupExportFile = null
                if (resultCode != RESULT_OK) {
                    // The user dismissed the create-document picker;
                    // exporting nothing is the intended outcome, so stay
                    // silent instead of showing a "not saved" error.
                    stagedFile?.delete()
                    nativeBackupExportFinished(BACKUP_STATUS_CANCELLED)
                    return
                }
                val uri = data?.data
                if (uri == null || stagedFile == null || !stagedFile.isFile) {
                    stagedFile?.delete()
                    nativeBackupExportFinished(BACKUP_STATUS_IO_FAILED)
                    return
                }
                // SAF I/O can block on slow cloud providers; run it off the
                // UI thread and post the outcome back.
                backupIo.execute {
                    val written = runCatching {
                        contentResolver.openOutputStream(uri)?.use { output ->
                            stagedFile.inputStream().use { input -> input.copyTo(output) }
                            output.flush()
                        } ?: error("No output stream for $uri")
                    }.isSuccess
                    // The staged copy is no longer needed once the write
                    // finished (or failed).
                    stagedFile.delete()
                    val status = if (written) BACKUP_STATUS_OK else BACKUP_STATUS_IO_FAILED
                    runOnUiThread { nativeBackupExportFinished(status) }
                }
            }
            BACKUP_IMPORT_REQUEST -> {
                if (resultCode != RESULT_OK) {
                    // The user dismissed the picker; importing nothing is the
                    // intended outcome, so stay silent instead of showing a
                    // read error.
                    nativeBackupImportFinished(BACKUP_STATUS_CANCELLED, null)
                    return
                }
                val uri = data?.data
                if (uri == null) {
                    nativeBackupImportFinished(BACKUP_STATUS_IO_FAILED, null)
                    return
                }
                backupIo.execute {
                    val payload = readBackupPayload(uri)
                    val status = if (payload != null) BACKUP_STATUS_OK else BACKUP_STATUS_IO_FAILED
                    runOnUiThread { nativeBackupImportFinished(status, payload) }
                }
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
        private const val PENDING_BACKUP_EXPORT = "pendingBackupExport"
        private const val PENDING_BACKUP_EXPORT_PATH = "pendingBackupExportPath"
        private const val PENDING_BACKUP_EXPORT_FILE = "pending-backup-export.json"

        // Backup status codes reported through nativeBackupExportFinished
        // (export) and nativeBackupImportFinished (import); mirror the
        // constants in screenroom-ui/src/android.rs. Nonzero is a failure.
        private const val BACKUP_STATUS_CANCELLED = 0
        private const val BACKUP_STATUS_NO_PICKER = 1
        private const val BACKUP_STATUS_IO_FAILED = 2
        private const val BACKUP_STATUS_OK = 3
    }
}
