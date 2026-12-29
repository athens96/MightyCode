package dev.mightycode.liveprogress

import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.graphics.drawable.Icon
import android.os.Build
import android.os.Bundle

internal data class ProgressStylePayload(
  val channelId: String,
  val smallIconRes: Int,
  val title: String,
  val content: String,
  val subText: String,
  val shortCriticalText: String,
  val percent: Int,
  val phase: String,
  val accentColor: Int,
  val segments: List<TrackSegment>,
  /** Shown as the time in the header (MC-312: a time, not a running clock). */
  val startedAtMs: Long,
  val ongoing: Boolean,
  /** An ongoing card the host stopped updating goes away after this long (0: never). */
  val timeoutAfterMs: Long,
  val onlyAlertOnce: Boolean,
  val autoCancel: Boolean,
  val requestPromotedOngoing: Boolean,
  val groupId: String,
  val sortKey: String,
  val contentIntent: PendingIntent?,
  /** The card's buttons (MC-285), at most three. */
  val actions: List<CardButton> = emptyList(),
  /** Kept with the card, so a button can draw it again. */
  val extras: Bundle = Bundle(),
  /** Posted anew without a sound (the card moved off the board). */
  val silent: Boolean = false,
)

/** A button as it is posted; `reply` asks for typed text first. */
internal data class CardButton(val title: String, val intent: PendingIntent, val reply: Boolean = false)

/**
 * Android 16 (API 36+) Live Updates (`android.app.Notification.ProgressStyle`) bridge.
 *
 * Uses compile-safe reflection so the module builds identically against compileSdk 34, 35,
 * and 36+ while activating genuine Android 16 Live Updates (status bar pill chip, AOD /
 * lockscreen promoted card, one plain segment per step: MC-312 dropped the moving tracker icon,
 * the "+N" end icons and the points) on API 36+ devices. Returns `null` on older API levels or if reflection is unavailable so
 * the caller seamlessly falls back to the custom high-DPI RemoteViews Uber layout.
 */
internal object ProgressStyleCompat {
  private const val API_ANDROID_16 = 36

  fun isApiSupported(): Boolean = Build.VERSION.SDK_INT >= API_ANDROID_16

  fun canPostPromoted(context: Context): Boolean {
    if (!isApiSupported()) return false
    return try {
      val manager = context.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager
        ?: return false
      val method = NotificationManager::class.java.getMethod("canPostPromotedNotifications")
      method.invoke(manager) as? Boolean ?: false
    } catch (_: Throwable) {
      false
    }
  }

  fun buildIfSupported(context: Context, payload: ProgressStylePayload): Notification? {
    if (!isApiSupported()) return null
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return null
    return try {
      val progressStyleClass = Class.forName("android.app.Notification\$ProgressStyle")
      val segmentClass = Class.forName("android.app.Notification\$ProgressStyle\$Segment")

      val style = progressStyleClass.getDeclaredConstructor().newInstance()
      val setProgress = progressStyleClass.getMethod("setProgress", Int::class.javaPrimitiveType)
      setProgress.invoke(style, payload.percent.coerceIn(0, 100))

      runCatching {
        progressStyleClass
          .getMethod("setStyledByProgress", Boolean::class.javaPrimitiveType)
          .invoke(style, true)
      }

      // Build ordered segments summing to 100
      val rawSegments = if (payload.segments.isNotEmpty()) {
        payload.segments
      } else {
        listOf(TrackSegment(100, payload.accentColor))
      }
      val segmentCtor = segmentClass.getDeclaredConstructor(Int::class.javaPrimitiveType)
      val setSegColor = segmentClass.getMethod("setColor", Int::class.javaPrimitiveType)
      val nativeSegments = ArrayList<Any>(rawSegments.size)
      for (seg in rawSegments) {
        if (seg.weight <= 0) continue
        val instance = segmentCtor.newInstance(seg.weight)
        setSegColor.invoke(instance, seg.color)
        nativeSegments.add(instance)
      }
      if (nativeSegments.isNotEmpty()) {
        progressStyleClass.getMethod("setProgressSegments", List::class.java).invoke(style, nativeSegments)
      }

      val builder = Notification.Builder(context, payload.channelId)
        .setSmallIcon(payload.smallIconRes)
        .setContentTitle(payload.title)
        .setContentText(payload.content)
        .setSubText(payload.subText.ifEmpty { null })
        .setColor(payload.accentColor)
        .setOngoing(payload.ongoing)
        .setOnlyAlertOnce(payload.onlyAlertOnce)
        .setAutoCancel(payload.autoCancel)
        .setVisibility(Notification.VISIBILITY_PRIVATE)
        .setCategory(Notification.CATEGORY_PROGRESS)
        .setGroup(payload.groupId)
        .setSortKey(payload.sortKey)
        .setStyle(style as Notification.Style)
        .addExtras(payload.extras)

      if (payload.contentIntent != null) {
        builder.setContentIntent(payload.contentIntent)
      }
      for (button in payload.actions) {
        val action = Notification.Action.Builder(null as Icon?, button.title, button.intent)
        if (button.reply) {
          action.addRemoteInput(
            android.app.RemoteInput.Builder(LiveProgressActionReceiver.EXTRA_TEXT).setLabel(button.title).build(),
          )
        }
        builder.addAction(action.build())
      }
      // A group whose summary alone alerts keeps its members quiet; nothing here is that summary.
      if (payload.silent) builder.setGroupAlertBehavior(Notification.GROUP_ALERT_SUMMARY)
      if (payload.ongoing && payload.timeoutAfterMs > 0L) {
        builder.setTimeoutAfter(payload.timeoutAfterMs)
      }
      if (payload.startedAtMs > 0L) {
        builder.setWhen(payload.startedAtMs)
        builder.setShowWhen(true)
      }

      // Promote to Android 16 Live Update chip in status bar & AOD when active
      if (payload.requestPromotedOngoing && payload.ongoing) {
        builder.addExtras(Bundle().apply {
          putBoolean("android.requestPromotedOngoing", true)
        })
        runCatching {
          Notification.Builder::class.java
            .getMethod("setRequestPromotedOngoing", Boolean::class.javaPrimitiveType)
            .invoke(builder, true)
        }
        if (payload.shortCriticalText.isNotBlank()) {
          runCatching {
            Notification.Builder::class.java
              .getMethod("setShortCriticalText", CharSequence::class.java)
              .invoke(builder, payload.shortCriticalText.take(7))
          }
        }
      }

      builder.build()
    } catch (_: Throwable) {
      null
    }
  }
}
