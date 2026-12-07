package local.screenroom

import android.accessibilityservice.AccessibilityService
import android.content.Intent
import android.os.SystemClock
import android.provider.Settings
import android.view.KeyEvent
import android.view.accessibility.AccessibilityEvent

class HomeOverride : AccessibilityService() {
    private var lastLaunch = 0L

    override fun onAccessibilityEvent(event: AccessibilityEvent?) {
        if (event?.eventType != AccessibilityEvent.TYPE_WINDOW_STATE_CHANGED ||
            event.packageName != "com.google.android.apps.tv.launcherx" ||
            !Settings.canDrawOverlays(this)) return

        val className = event.className?.toString().orEmpty()
        // Android handles Home first so HDMI playback devices can send One Touch Play.
        if (className == "com.google.android.apps.tv.launcherx.home.HomeActivity") {
            if (lastLaunch == 0L || SystemClock.uptimeMillis() - lastLaunch >= 600) showHome()
        } else if (className.contains("Apps", ignoreCase = true)) {
            if (lastLaunch == 0L || SystemClock.uptimeMillis() - lastLaunch >= 600) showAllApps()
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
