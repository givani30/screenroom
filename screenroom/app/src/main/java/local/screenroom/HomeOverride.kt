package local.screenroom

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.AccessibilityServiceInfo
import android.content.Intent
import android.os.SystemClock
import android.provider.Settings
import android.view.KeyEvent
import android.view.accessibility.AccessibilityEvent

class HomeOverride : AccessibilityService() {
    private var lastLaunch = 0L
    private var watchedPackages: Set<String> = emptySet()

    override fun onServiceConnected() {
        super.onServiceConnected()
        // OR into the existing flags so the manifest-declared configuration is preserved;
        // without this flag KEYCODE_ALL_APPS is not delivered to onKeyEvent.
        serviceInfo = serviceInfo?.apply {
            flags = flags or AccessibilityServiceInfo.FLAG_REQUEST_FILTER_KEY_EVENTS
        }
        refreshWatchedPackages()
    }

    private fun refreshWatchedPackages(): Set<String> {
        val packages = linkedSetOf(
            "com.google.android.apps.tv.launcherx",
            "com.google.android.tvlauncher",
        )
        val homeIntent = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME)
        packageManager.queryIntentActivities(homeIntent, 0)
            .mapNotNull { it.activityInfo?.packageName }
            .filter { it != packageName }
            .forEach(packages::add)

        if (packages != watchedPackages) {
            watchedPackages = packages
            serviceInfo = serviceInfo?.apply {
                packageNames = packages.toTypedArray()
            }
        }
        return watchedPackages
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) {
        if (event?.eventType != AccessibilityEvent.TYPE_WINDOW_STATE_CHANGED ||
            !Settings.canDrawOverlays(this)) return

        val pkg = event.packageName?.toString() ?: return
        val targets = watchedPackages.ifEmpty { refreshWatchedPackages() }
        if (pkg !in targets) return

        val className = event.className?.toString().orEmpty()
        val now = SystemClock.uptimeMillis()
        // Android handles Home first so HDMI playback devices can send One Touch Play.
        if (className.contains("Apps", ignoreCase = true)) {
            if (lastLaunch == 0L || now - lastLaunch >= 600) showAllApps()
        } else if (
            className == "com.google.android.apps.tv.launcherx.home.HomeActivity" ||
            className.endsWith(".HomeActivity") ||
            className.endsWith(".MainActivity") ||
            className.contains("Launcher", ignoreCase = true)
        ) {
            if (lastLaunch == 0L || now - lastLaunch >= 600) showHome()
        }
    }

    override fun onKeyEvent(event: KeyEvent?): Boolean {
        if (event?.keyCode != KeyEvent.KEYCODE_ALL_APPS || !Settings.canDrawOverlays(this)) {
            return super.onKeyEvent(event)
        }
        if (event.action == KeyEvent.ACTION_DOWN && event.repeatCount == 0 &&
            (lastLaunch == 0L || SystemClock.uptimeMillis() - lastLaunch >= 300)) {
            showAllApps()
        }
        return true
    }

    override fun onInterrupt() = Unit

    private fun showHome() {
        lastLaunch = SystemClock.uptimeMillis()
        startActivity(Intent(this, HomeActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP))
    }

    private fun showAllApps() {
        lastLaunch = SystemClock.uptimeMillis()
        startActivity(
            Intent(this, HomeActivity::class.java)
                .setAction(Intent.ACTION_ALL_APPS)
                .addFlags(
                    Intent.FLAG_ACTIVITY_NEW_TASK or
                        Intent.FLAG_ACTIVITY_CLEAR_TOP or
                        Intent.FLAG_ACTIVITY_SINGLE_TOP
                )
        )
    }
}
