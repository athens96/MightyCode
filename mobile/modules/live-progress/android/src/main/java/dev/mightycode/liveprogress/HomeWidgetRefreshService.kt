package dev.mightycode.liveprogress

import android.content.Intent
import android.os.Bundle
import com.facebook.react.HeadlessJsTaskService
import com.facebook.react.bridge.Arguments
import com.facebook.react.jstasks.HeadlessJsTaskConfig

/**
 * MC-475: runs the JS task `MightyHomeWidgetRefresh` for the widget's refresh button, starting React when the app is
 * closed. The task reads the computers again, writes the widget's snapshot and ends the refresh (`endHomeWidgetRefresh`).
 */
class HomeWidgetRefreshService : HeadlessJsTaskService() {
  companion object {
    private const val TASK_KEY = "MightyHomeWidgetRefresh"
    /** Below the widget's 45 s "Updating…" so the pill never outlives a stuck task by much. */
    private const val TIMEOUT_MS = 40_000L
  }

  override fun getTaskConfig(intent: Intent?): HeadlessJsTaskConfig =
    // Allowed in the foreground too: the button works the same while the app is open.
    HeadlessJsTaskConfig(TASK_KEY, Arguments.fromBundle(intent?.extras ?: Bundle()), TIMEOUT_MS, true)
}
