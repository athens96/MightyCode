package dev.mightycode.liveprogress

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.view.View
import android.widget.RemoteViews
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition

/**
 * Native Android live-progress notification renderer for Mighty Code.
 *
 * Delivers Uber / KakaoMap-grade progress notifications:
 * - Android 16 (API 36+): Native `Notification.ProgressStyle` Live Updates with segmented route
 *   line, milestone stops, directional tracker icon, and compact status-bar chip.
 * - Android 8-15 (API 26-35) & fallback: `NotificationCompat.DecoratedCustomViewStyle` with
 *   custom collapsed + expanded `RemoteViews` and a high-DPI Canvas-rendered segmented route
 *   progress track with moving navigation puck.
 */
class MightyLiveProgressModule : Module() {
  companion object {
    private const val DEFAULT_TAG = "mighty-live"
    private const val DEFAULT_CHANNEL = "live"
    private const val DEFAULT_ACCENT = "#2A5FEE"
    private const val DEFAULT_TRACK = "#DDE1E9"
    private val STEP_KINDS = setOf("analyze", "work", "verify", "finish")
    private val STEP_STATES = setOf("done", "current", "pending")
    /** The phone shows at most five steps (`MAX_VISIBLE_STEPS`); anything past them is not drawn. */
    private const val MAX_SHOWN_STEPS = 5
  }

  private fun stableNotificationId(id: String): Int {
    // Deterministic 31-bit non-zero hash so repeated updates morph the exact same shade card.
    var hash = 0x811c9dc5.toInt()
    for (ch in id) {
      hash = hash xor ch.code
      hash *= 0x01000193
    }
    val positive = hash and 0x7fffffff
    return if (positive == 0) 1 else positive
  }

  private fun resolveSmallIcon(context: Context): Int {
    val pkg = context.packageName
    val res = context.resources
    for (name in listOf("notification_icon", "ic_notification", "ic_stat_mighty")) {
      val found = res.getIdentifier(name, "drawable", pkg)
      if (found != 0) return found
    }
    return R.drawable.ic_mighty_live_status
  }

  private fun createContentIntent(context: Context, id: String, deepLink: String?): PendingIntent? {
    val intent = if (!deepLink.isNullOrBlank()) {
      Intent(Intent.ACTION_VIEW, Uri.parse(deepLink)).apply {
        setPackage(context.packageName)
        addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_NEW_TASK)
      }
    } else {
      context.packageManager.getLaunchIntentForPackage(context.packageName)?.apply {
        addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
      }
    } ?: return null

    val flags = PendingIntent.FLAG_UPDATE_CURRENT or
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) PendingIntent.FLAG_IMMUTABLE else 0
    return PendingIntent.getActivity(context, stableNotificationId("tap:$id"), intent, flags)
  }

  private fun parseSegments(raw: Any?): List<TrackSegment> {
    val list = raw as? List<*> ?: return emptyList()
    val out = ArrayList<TrackSegment>(list.size)
    for (item in list) {
      val map = item as? Map<*, *> ?: continue
      val weight = (map["weight"] as? Number)?.toInt() ?: continue
      val color = ProgressTrackRenderer.parseColorOr(map["color"] as? String, Color.parseColor(DEFAULT_ACCENT))
      if (weight > 0) out.add(TrackSegment(weight, color))
    }
    return out
  }

  /** The shown plan steps (MC-275); an older payload has none and draws the plain track. Unknown values fall back to a pending work step. */
  private fun parseSteps(raw: Any?): List<TrackStep> {
    val list = raw as? List<*> ?: return emptyList()
    val out = ArrayList<TrackStep>(minOf(list.size, MAX_SHOWN_STEPS))
    for (item in list) {
      if (out.size >= MAX_SHOWN_STEPS) break
      val map = item as? Map<*, *> ?: continue
      val kind = (map["kind"] as? String)?.takeIf { it in STEP_KINDS } ?: "work"
      val state = (map["state"] as? String)?.takeIf { it in STEP_STATES } ?: "pending"
      out.add(TrackStep(kind, state))
    }
    return out
  }

  private fun parseCount(raw: Any?): Int = ((raw as? Number)?.toInt() ?: 0).coerceIn(0, 9_999)

  private fun parseMilestones(raw: Any?): List<TrackMilestone> {
    val list = raw as? List<*> ?: return emptyList()
    val out = ArrayList<TrackMilestone>(list.size)
    for (item in list) {
      val map = item as? Map<*, *> ?: continue
      val pos = (map["position"] as? Number)?.toInt() ?: continue
      val reached = (map["reached"] as? Boolean) ?: false
      val current = (map["current"] as? Boolean) ?: false
      out.add(TrackMilestone(pos.coerceIn(0, 100), reached, current))
    }
    return out
  }

  private fun buildCustomRemoteNotification(
    context: Context,
    smallIconRes: Int,
    channelId: String,
    title: String,
    badgeLabel: String,
    progressText: String,
    contentLine: String,
    subText: String,
    stageStart: String,
    stageCurrent: String,
    stageEnd: String,
    percent: Int,
    phase: String,
    accentColor: Int,
    trackColor: Int,
    segments: List<TrackSegment>,
    milestones: List<TrackMilestone>,
    steps: List<TrackStep>,
    hiddenBefore: Int,
    hiddenAfter: Int,
    startedAtMs: Long,
    ongoing: Boolean,
    timeoutAfterMs: Long,
    onlyAlertOnce: Boolean,
    autoCancel: Boolean,
    groupId: String,
    sortKey: String,
    contentIntent: PendingIntent?,
  ): Notification {
    val pkg = context.packageName
    val night = ProgressTrackRenderer.isNightMode(context)
    val readoutColor = if (night) ProgressTrackRenderer.lighten(accentColor, 0.35f) else accentColor

    val collapsedBadge = ProgressTrackRenderer.renderBadgePill(context, badgeLabel, accentColor, phase, expanded = false)
    val expandedBadge = ProgressTrackRenderer.renderBadgePill(context, badgeLabel, accentColor, phase, expanded = true)
    val collapsedTrack = ProgressTrackRenderer.renderTrackBitmap(
      context, percent, phase, accentColor, trackColor, segments, milestones, expanded = false,
      steps = steps, hiddenBefore = hiddenBefore, hiddenAfter = hiddenAfter,
    )
    val expandedTrack = ProgressTrackRenderer.renderTrackBitmap(
      context, percent, phase, accentColor, trackColor, segments, milestones, expanded = true,
      steps = steps, hiddenBefore = hiddenBefore, hiddenAfter = hiddenAfter,
    )

    val collapsed = RemoteViews(pkg, R.layout.mighty_live_progress_collapsed).apply {
      setImageViewBitmap(R.id.mighty_live_badge_img, collapsedBadge)
      setTextViewText(R.id.mighty_live_title, title)
      setTextViewText(R.id.mighty_live_progress_text, progressText)
      setTextColor(R.id.mighty_live_progress_text, readoutColor)
      setTextViewText(R.id.mighty_live_content, contentLine)
      setViewVisibility(R.id.mighty_live_content, if (contentLine.isBlank()) View.GONE else View.VISIBLE)
      setImageViewBitmap(R.id.mighty_live_track, collapsedTrack)
    }

    val expanded = RemoteViews(pkg, R.layout.mighty_live_progress_expanded).apply {
      setImageViewBitmap(R.id.mighty_live_badge_img, expandedBadge)
      setTextViewText(R.id.mighty_live_title, title)
      setTextViewText(R.id.mighty_live_progress_text, progressText)
      setTextColor(R.id.mighty_live_progress_text, readoutColor)
      setTextViewText(R.id.mighty_live_content, contentLine)
      setViewVisibility(R.id.mighty_live_content, if (contentLine.isBlank()) View.GONE else View.VISIBLE)
      setImageViewBitmap(R.id.mighty_live_track, expandedTrack)
      setTextViewText(R.id.mighty_live_stage_start, stageStart)
      setTextViewText(R.id.mighty_live_stage_current, stageCurrent)
      setTextColor(R.id.mighty_live_stage_current, readoutColor)
      setTextViewText(R.id.mighty_live_stage_end, stageEnd)
    }

    val builder = NotificationCompat.Builder(context, channelId)
      .setSmallIcon(smallIconRes)
      .setContentTitle(title)
      .setContentText(contentLine)
      .setSubText(subText.ifEmpty { null })
      .setColor(accentColor)
      .setOngoing(ongoing)
      .setOnlyAlertOnce(onlyAlertOnce)
      .setAutoCancel(autoCancel)
      .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
      .setCategory(NotificationCompat.CATEGORY_PROGRESS)
      .setGroup(groupId)
      .setGroupAlertBehavior(NotificationCompat.GROUP_ALERT_CHILDREN)
      .setSortKey(sortKey)
      .setStyle(NotificationCompat.DecoratedCustomViewStyle())
      .setCustomContentView(collapsed)
      .setCustomBigContentView(expanded)
      .setCustomHeadsUpContentView(collapsed)

    if (contentIntent != null) {
      builder.setContentIntent(contentIntent)
    }
    if (ongoing && timeoutAfterMs > 0L) {
      builder.setTimeoutAfter(timeoutAfterMs)
    }
    if (startedAtMs > 0L) {
      builder.setWhen(startedAtMs)
      builder.setShowWhen(true)
      builder.setUsesChronometer(ongoing && phase != "waiting")
    }
    return builder.build()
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
      val id = (payload["id"] as? String)?.takeIf { it.isNotBlank() } ?: return@Function false
      val tag = (payload["tag"] as? String)?.takeIf { it.isNotBlank() } ?: DEFAULT_TAG
      val channelId = (payload["channelId"] as? String)?.takeIf { it.isNotBlank() } ?: DEFAULT_CHANNEL
      val statusLine = (payload["statusLine"] as? String) ?: ""
      val title = (payload["title"] as? String)?.takeIf { it.isNotBlank() } ?: statusLine
      val badgeLabel = (payload["badgeLabel"] as? String) ?: ""
      val progressText = (payload["progressText"] as? String) ?: ""
      val contentLine = (payload["contentLine"] as? String) ?: ""
      val subText = (payload["subText"] as? String) ?: ""
      val shortCriticalText = (payload["shortCriticalText"] as? String) ?: ""
      val stageStart = (payload["stageStart"] as? String) ?: ""
      val stageCurrent = (payload["stageCaption"] as? String) ?: ""
      val stageEnd = (payload["stageEnd"] as? String) ?: ""
      val percent = ((payload["percent"] as? Number)?.toInt() ?: 0).coerceIn(0, 100)
      // The marker's place on the drawn track (relative to the shown steps); an older payload has only `percent`.
      val trackPercent = ((payload["trackPercent"] as? Number)?.toInt() ?: percent).coerceIn(0, 100)
      val phase = (payload["phase"] as? String) ?: "working"
      val accentColor = ProgressTrackRenderer.parseColorOr(payload["accentColor"] as? String, Color.parseColor(DEFAULT_ACCENT))
      val trackColor = ProgressTrackRenderer.parseColorOr(payload["trackColor"] as? String, Color.parseColor(DEFAULT_TRACK))
      val segments = parseSegments(payload["segments"])
      val milestones = parseMilestones(payload["milestones"])
      val steps = parseSteps(payload["steps"])
      val hiddenBefore = if (steps.isEmpty()) 0 else parseCount(payload["hiddenBefore"])
      val hiddenAfter = if (steps.isEmpty()) 0 else parseCount(payload["hiddenAfter"])
      val startedAtMs = (payload["startedAtMs"] as? Number)?.toLong() ?: 0L
      val ongoing = (payload["ongoing"] as? Boolean) ?: false
      val timeoutAfterMs = ((payload["timeoutAfterMs"] as? Number)?.toLong() ?: 0L).coerceIn(0L, 30L * 60_000L)
      val onlyAlertOnce = (payload["onlyAlertOnce"] as? Boolean) ?: true
      val autoCancel = (payload["autoCancel"] as? Boolean) ?: !ongoing
      val requestPromotedOngoing = (payload["requestPromotedOngoing"] as? Boolean) ?: ongoing
      val groupId = (payload["groupId"] as? String)?.takeIf { it.isNotBlank() } ?: "mightycode:live"
      val sortKey = (payload["sortKey"] as? String) ?: "1-live"
      val deepLink = payload["deepLink"] as? String

      val smallIconRes = resolveSmallIcon(context)
      val contentIntent = createContentIntent(context, id, deepLink)

      val nativePromoted = if (ProgressStyleCompat.isApiSupported() && requestPromotedOngoing) {
        ProgressStyleCompat.buildIfSupported(
          context,
          ProgressStylePayload(
            channelId = channelId,
            smallIconRes = smallIconRes,
            title = statusLine.ifBlank { title },
            content = contentLine,
            subText = subText,
            shortCriticalText = shortCriticalText,
            percent = trackPercent,
            phase = phase,
            accentColor = accentColor,
            segments = segments,
            milestones = milestones,
            steps = steps,
            hiddenBefore = hiddenBefore,
            hiddenAfter = hiddenAfter,
            startedAtMs = startedAtMs,
            ongoing = ongoing,
            timeoutAfterMs = timeoutAfterMs,
            onlyAlertOnce = onlyAlertOnce,
            autoCancel = autoCancel,
            requestPromotedOngoing = requestPromotedOngoing,
            groupId = groupId,
            sortKey = sortKey,
            contentIntent = contentIntent,
          ),
        )
      } else {
        null
      }

      val notification = nativePromoted ?: buildCustomRemoteNotification(
        context = context,
        smallIconRes = smallIconRes,
        channelId = channelId,
        title = title,
        badgeLabel = badgeLabel,
        progressText = progressText,
        contentLine = contentLine,
        subText = subText,
        stageStart = stageStart,
        stageCurrent = stageCurrent,
        stageEnd = stageEnd,
        percent = trackPercent,
        phase = phase,
        accentColor = accentColor,
        trackColor = trackColor,
        segments = segments,
        milestones = milestones,
        steps = steps,
        hiddenBefore = hiddenBefore,
        hiddenAfter = hiddenAfter,
        startedAtMs = startedAtMs,
        ongoing = ongoing,
        timeoutAfterMs = timeoutAfterMs,
        onlyAlertOnce = onlyAlertOnce,
        autoCancel = autoCancel,
        groupId = groupId,
        sortKey = sortKey,
        contentIntent = contentIntent,
      )

      try {
        NotificationManagerCompat.from(context).notify(tag, stableNotificationId(id), notification)
        true
      } catch (_: SecurityException) {
        false
      } catch (_: Throwable) {
        false
      }
    }

    Function("cancel") { id: String, tag: String? ->
      val context = appContext.reactContext ?: return@Function false
      try {
        NotificationManagerCompat.from(context).cancel(tag?.takeIf { it.isNotBlank() } ?: DEFAULT_TAG, stableNotificationId(id))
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
