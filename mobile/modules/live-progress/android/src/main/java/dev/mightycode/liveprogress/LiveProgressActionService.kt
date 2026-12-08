package dev.mightycode.liveprogress

import android.content.Intent
import com.facebook.react.HeadlessJsTaskService
import com.facebook.react.bridge.Arguments
import com.facebook.react.jstasks.HeadlessJsTaskConfig

/**
 * Runs the JS task `MightyLiveProgressAction` (mobile/src/lib/push/live-actions.ts, registered in index.js) for a live card's
 * button, starting React when the app is closed. The extras are the receiver's: the card, the button and ids only.
 */
class LiveProgressActionService : HeadlessJsTaskService() {
  companion object {
    private const val TASK_KEY = "MightyLiveProgressAction"
    /** The task asks the host with its own 15 s limit; this only stops a stuck one. */
    private const val TIMEOUT_MS = 45_000L
  }

  override fun getTaskConfig(intent: Intent?): HeadlessJsTaskConfig? {
    val extras = intent?.extras ?: return null
    // Allowed in the foreground too: the same path answers while the app is open.
    return HeadlessJsTaskConfig(TASK_KEY, Arguments.fromBundle(extras), TIMEOUT_MS, true)
  }
}
