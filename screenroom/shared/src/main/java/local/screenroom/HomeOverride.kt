package local.screenroom

import android.accessibilityservice.AccessibilityService
import android.content.Intent
import android.os.SystemClock
import android.provider.Settings
import android.view.accessibility.AccessibilityEvent

class HomeOverride : AccessibilityService() {
    private var lastLaunch = 0L

    override fun onAccessibilityEvent(event: AccessibilityEvent?) {
        if (event?.eventType != AccessibilityEvent.TYPE_WINDOW_STATE_CHANGED ||
            event.packageName != "com.google.android.apps.tv.launcherx" ||
            event.className != "com.google.android.apps.tv.launcherx.home.HomeActivity" ||
            !Settings.canDrawOverlays(this)) return

        // Android handles Home first so HDMI playback devices can send One Touch Play.
        if (lastLaunch == 0L || SystemClock.uptimeMillis() - lastLaunch >= 600) showHome()
    }

    override fun onInterrupt() = Unit

    private fun showHome() {
        lastLaunch = SystemClock.uptimeMillis()
        startActivity(Intent(this, HomeActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP))
    }
}
