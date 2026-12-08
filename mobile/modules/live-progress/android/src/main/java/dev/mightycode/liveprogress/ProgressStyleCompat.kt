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
  val milestones: List<TrackMilestone>,
  /** The shown plan steps (MC-275); empty for a run without steps or an older payload. */
  val steps: List<TrackStep> = emptyList(),
  /** Plan steps left out before and after `steps`: shown as a chevron start or end icon with "+N". */
  val hiddenBefore: Int = 0,
  val hiddenAfter: Int = 0,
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
  val actions: List<Pair<String, PendingIntent>> = emptyList(),
  /** Kept with the card, so a button can draw it again. */
  val extras: Bundle = Bundle(),
)

/**
 * Android 16 (API 36+) Live Updates (`android.app.Notification.ProgressStyle`) bridge.
 *
 * Uses compile-safe reflection so the module builds identically against compileSdk 34, 35,
 * and 36+ while activating genuine Android 16 Live Updates (status bar pill chip, AOD /
 * lockscreen promoted card, segmented ProgressStyle route line + moving tracker icon) on
 * API 36+ devices. Returns `null` on older API levels or if reflection is unavailable so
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
      val pointClass = Class.forName("android.app.Notification\$ProgressStyle\$Point")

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

      // Build intermediate milestone points along the progress line (endpoints are native caps)
      if (payload.milestones.isNotEmpty()) {
        val pointCtor = pointClass.getDeclaredConstructor(Int::class.javaPrimitiveType)
        val setPointColor = pointClass.getMethod("setColor", Int::class.javaPrimitiveType)
        val nativePoints = ArrayList<Any>(payload.milestones.size)
        for (m in payload.milestones) {
          if (m.position <= 0 || m.position >= 100) continue
          val instance = pointCtor.newInstance(m.position)
          if (m.reached) {
            setPointColor.invoke(instance, payload.accentColor)
          }
          nativePoints.add(instance)
        }
        if (nativePoints.isNotEmpty()) {
          progressStyleClass.getMethod("setProgressPoints", List::class.java).invoke(style, nativePoints)
        }
      }

      // Moving tracker icon (navigation puck): the current step's kind glyph, or the phase glyph
      val currentKind = payload.steps.firstOrNull { it.state == "current" }?.kind
      val trackerIcon = ProgressTrackRenderer.renderTrackerIcon(context, payload.accentColor, payload.phase, currentKind)
      if (trackerIcon != null) {
        runCatching {
          progressStyleClass.getMethod("setProgressTrackerIcon", Icon::class.java).invoke(style, trackerIcon)
        }
      }

      // Steps left out of the shown window: a chevron with "+N" at that end says the track goes on
      if (payload.steps.isNotEmpty()) {
        if (payload.hiddenBefore > 0) {
          ProgressTrackRenderer.renderEdgeIcon(context, payload.hiddenBefore, start = true)?.let { icon ->
            runCatching {
              progressStyleClass.getMethod("setProgressStartIcon", Icon::class.java).invoke(style, icon)
            }
          }
        }
        if (payload.hiddenAfter > 0) {
          ProgressTrackRenderer.renderEdgeIcon(context, payload.hiddenAfter, start = false)?.let { icon ->
            runCatching {
              progressStyleClass.getMethod("setProgressEndIcon", Icon::class.java).invoke(style, icon)
            }
          }
        }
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
      for ((title, intent) in payload.actions) {
        builder.addAction(Notification.Action.Builder(null as Icon?, title, intent).build())
      }
      if (payload.ongoing && payload.timeoutAfterMs > 0L) {
        builder.setTimeoutAfter(payload.timeoutAfterMs)
      }
      if (payload.startedAtMs > 0L) {
        builder.setWhen(payload.startedAtMs)
        builder.setShowWhen(true)
        builder.setUsesChronometer(payload.ongoing && payload.phase != "waiting")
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
