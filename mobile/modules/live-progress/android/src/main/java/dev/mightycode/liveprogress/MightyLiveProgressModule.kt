package dev.mightycode.liveprogress

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.Context
import android.os.Build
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

    AsyncFunction("setHomeWidget") { json: String? ->
      val context = appContext.reactContext ?: return@AsyncFunction false
      MightyHomeWidget.setSnapshot(context, json)
    }

    // MC-475: the widget's layout, `limits` (the default), `rings` or `tasks`. False for an unknown name.
    AsyncFunction("setHomeWidgetLayout") { layout: String ->
      val context = appContext.reactContext ?: return@AsyncFunction false
      MightyHomeWidget.setLayout(context, layout)
    }

    Function("getHomeWidgetLayout") {
      val context = appContext.reactContext ?: return@Function HomeWidgetViews.PROGRESS
      MightyHomeWidget.layout(context)
    }

    // MC-475: the refresh task calls this when it ends, also when nothing changed, so the widget stops saying "Updating…".
    Function("endHomeWidgetRefresh") {
      val context = appContext.reactContext ?: return@Function Unit
      MightyHomeWidget.endRefresh(context)
    }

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
      LiveCardNotifier.post(context, LiveCard(payload), fromApp = true)
    }

    Function("showOutcome") { id: String, tag: String, text: String, keepActions: Boolean, requestId: String? ->
      val context = appContext.reactContext ?: return@Function false
      LiveCardNotifier.showOutcome(context, id, tag.ifBlank { DEFAULT_TAG }, text, keepActions, requestId)
    }

    // MC-569: the cards whose question or permission is still open, so the app can settle one answered elsewhere.
    Function("askingCards") {
      val context = appContext.reactContext ?: return@Function emptyList<Map<String, String>>()
      LiveCardNotifier.asking(context).map { card ->
        val target = card.target
        mapOf(
          "id" to card.id, "tag" to card.tag, "storageId" to target.storageId, "sessionId" to target.sessionId,
          "requestId" to target.requestId, "runId" to target.runId,
        )
      }
    }

    Function("setCardLayout") { layout: String ->
      val context = appContext.reactContext ?: return@Function false
      LiveCardNotifier.setLayout(context, layout)
    }

    Function("cancel") { id: String, tag: String? ->
      val context = appContext.reactContext ?: return@Function false
      LiveCardNotifier.cancel(context, id, tag?.takeIf { it.isNotBlank() } ?: DEFAULT_TAG)
    }

    Function("cancelAll") {
      val context = appContext.reactContext ?: return@Function false
      LiveCardNotifier.cancelAll(context)
    }
  }
}
