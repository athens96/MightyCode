package dev.mightycode.liveprogress

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.Context
import android.os.Build
import androidx.core.app.NotificationManagerCompat
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition

/**
 * The live progress card (MC-275, MC-285): `LiveCardNotifier` builds and posts it (Android 16 `ProgressStyle` while it runs,
 * the collapsed/expanded `RemoteViews` otherwise), `LiveProgressActionReceiver` takes its buttons.
 */
class MightyLiveProgressModule : Module() {
  companion object {
    private const val DEFAULT_TAG = "mighty-live"
  }

  override fun definition() = ModuleDefinition {
    Name("MightyLiveProgress")

    Function("isSupported") {
      Build.VERSION.SDK_INT >= Build.VERSION_CODES.O
    }

    Function("supportsPromotedLiveUpdates") {
      val context = appContext.reactContext ?: return@Function false
      ProgressStyleCompat.canPostPromoted(context)
    }

    Function("ensureChannel") { channelId: String, name: String, description: String, importance: Int ->
      val context = appContext.reactContext ?: return@Function false
      if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return@Function true
      val manager = context.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager
        ?: return@Function false
      val level = when (importance) {
        4 -> NotificationManager.IMPORTANCE_HIGH
        3 -> NotificationManager.IMPORTANCE_DEFAULT
        1 -> NotificationManager.IMPORTANCE_MIN
        else -> NotificationManager.IMPORTANCE_LOW
      }
      val channel = NotificationChannel(channelId, name, level).apply {
        this.description = description
        lockscreenVisibility = Notification.VISIBILITY_PRIVATE
        if (level <= NotificationManager.IMPORTANCE_LOW) {
          setShowBadge(false)
          enableVibration(false)
          enableLights(false)
          setSound(null, null)
        }
      }
      manager.createNotificationChannel(channel)
      true
    }

    Function("showProgress") { payload: Map<String, Any?> ->
      val context = appContext.reactContext ?: return@Function false
      LiveCardNotifier.post(context, LiveCard(payload))
    }

    Function("showOutcome") { id: String, tag: String, text: String, keepActions: Boolean, requestId: String? ->
      val context = appContext.reactContext ?: return@Function false
      LiveCardNotifier.showOutcome(context, id, tag.ifBlank { DEFAULT_TAG }, text, keepActions, requestId)
    }

    Function("cancel") { id: String, tag: String? ->
      val context = appContext.reactContext ?: return@Function false
      try {
        NotificationManagerCompat.from(context).cancel(
          tag?.takeIf { it.isNotBlank() } ?: DEFAULT_TAG,
          LiveCardNotifier.stableNotificationId(id),
        )
        true
      } catch (_: Throwable) {
        false
      }
    }

    Function("cancelAll") {
      val context = appContext.reactContext ?: return@Function false
      if (Build.VERSION.SDK_INT < Build.VERSION_CODES.M) return@Function false
      try {
        val manager = context.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager
          ?: return@Function false
        for (active in manager.activeNotifications) {
          if (active.tag == DEFAULT_TAG) {
            manager.cancel(active.tag, active.id)
          }
        }
        true
      } catch (_: Throwable) {
        false
      }
    }
  }
}
