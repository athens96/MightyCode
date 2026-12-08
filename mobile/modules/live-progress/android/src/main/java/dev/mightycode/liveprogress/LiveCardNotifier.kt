package dev.mightycode.liveprogress

import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.graphics.Typeface
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.text.SpannableString
import android.text.Spanned
import android.text.style.StyleSpan
import android.view.View
import android.widget.RemoteViews
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat

/**
 * Builds and posts a live card (MC-285), and posts it again as its buttons change it.
 *
 * - Android 16 (API 36+), while running or waiting: `Notification.ProgressStyle` (title = the current step, text = the task,
 *   one segment per step, the status-bar chip, the buttons).
 * - Otherwise: `DecoratedCustomViewStyle` with the collapsed (B) and expanded (B + the short step list A) `RemoteViews`.
 *
 * The payload the app sent is kept in the card's extras, so a button can draw the card again (the 멈출까요? card, what the
 * answer was) without the app, even after its process ended.
 */
internal object LiveCardNotifier {
  private const val EXTRA_PAYLOAD = "dev.mightycode.liveprogress.payload"
  private const val EXTRA_OVERRIDE = "dev.mightycode.liveprogress.override"
  /** Buttons that open the app; every other one goes through `LiveProgressActionReceiver`. */
  private val OPENERS = setOf("open", "result")
  /** Android shows at most three buttons on a notification. */
  private const val MAX_ACTIONS = 3

  private val ROW_IDS = intArrayOf(R.id.mighty_live_row_0, R.id.mighty_live_row_1, R.id.mighty_live_row_2, R.id.mighty_live_row_3)
  private val ROW_ICON_IDS =
    intArrayOf(R.id.mighty_live_row_0_icon, R.id.mighty_live_row_1_icon, R.id.mighty_live_row_2_icon, R.id.mighty_live_row_3_icon)
  private val ROW_TEXT_IDS =
    intArrayOf(R.id.mighty_live_row_0_text, R.id.mighty_live_row_1_text, R.id.mighty_live_row_2_text, R.id.mighty_live_row_3_text)

  fun stableNotificationId(id: String): Int {
    // Deterministic 31-bit non-zero hash so repeated updates morph the exact same shade card.
    var hash = 0x811c9dc5.toInt()
    for (ch in id) {
      hash = hash xor ch.code
      hash *= 0x01000193
    }
    val positive = hash and 0x7fffffff
    return if (positive == 0) 1 else positive
  }

  /** Posts `card` as the app sent it (no override). False when the card has no id or the system refused it. */
  fun post(context: Context, card: LiveCard, override: CardOverride? = null): Boolean {
    if (card.id.isBlank()) return false
    return try {
      NotificationManagerCompat.from(context).notify(card.tag, stableNotificationId(card.id), build(context, card, override))
      true
    } catch (_: SecurityException) {
      false
    } catch (_: Throwable) {
      false
    }
  }

  /** The card shown as (`tag`, `id`), with its override, or null when it is not shown (or was posted by an older module). */
  fun shown(context: Context, id: String, tag: String): Pair<LiveCard, CardOverride?>? {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.M) return null
    return try {
      val manager = context.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return null
      val number = stableNotificationId(id)
      val active = manager.activeNotifications.firstOrNull { it.tag == tag && it.id == number } ?: return null
      val extras = active.notification.extras
      val card = LiveCard.fromJson(extras.getString(EXTRA_PAYLOAD)) ?: return null
      card to CardOverride.fromJson(extras.getString(EXTRA_OVERRIDE))
    } catch (_: Throwable) {
      null
    }
  }

  /** Draws the shown card again with `override` (null: as the app sent it). False when it is not shown. */
  fun redraw(context: Context, id: String, tag: String, override: CardOverride?): Boolean {
    val (card, _) = shown(context, id, tag) ?: return false
    return post(context, card, override)
  }

  /** The 멈출까요? card goes back to the plain one once its time is up (a later update may already have replaced it). */
  fun endConfirm(context: Context, id: String, tag: String) {
    val (card, override) = shown(context, id, tag) ?: return
    if (override?.mode == CardOverride.CONFIRM && System.currentTimeMillis() >= override.until) post(context, card, null)
  }

  /**
   * Shows `text` as what a button did. With `requestId`, only a card still asking about that request changes (an answer from
   * the permission notification must not touch a card that moved on to another request).
   */
  fun showOutcome(context: Context, id: String, tag: String, text: String, keepActions: Boolean, requestId: String?): Boolean {
    val (card, _) = shown(context, id, tag) ?: return false
    if (!requestId.isNullOrEmpty() && card.target.requestId != requestId) return false
    return post(context, card, CardOverride(CardOverride.OUTCOME, text = text, keepActions = keepActions))
  }

  private fun build(context: Context, card: LiveCard, override: CardOverride?): Notification {
    val smallIcon = resolveSmallIcon(context)
    val contentIntent = activityIntent(context, card, "tap:${card.id}")
    val actions = actionsFor(card, override).take(MAX_ACTIONS).mapNotNull { action ->
      val intent = if (action.id in OPENERS) {
        activityIntent(context, card, "act:${card.id}:${action.id}")
      } else {
        LiveProgressActionReceiver.pendingIntent(context, card, action.id)
      }
      intent?.let { action.title to it }
    }
    val extras = Bundle().apply {
      putString(EXTRA_PAYLOAD, card.toJson())
      if (override != null) putString(EXTRA_OVERRIDE, override.toJson())
    }
    // A button's redraw never sounds again.
    val onlyAlertOnce = card.onlyAlertOnce || override != null
    val note = noteFor(card, override)

    if (ProgressStyleCompat.isApiSupported() && card.requestPromotedOngoing) {
      val steps = card.steps
      ProgressStyleCompat.buildIfSupported(
        context,
        ProgressStylePayload(
          channelId = card.channelId,
          smallIconRes = smallIcon,
          title = card.stepTitle,
          content = note?.first ?: card.title,
          subText = card.subText,
          shortCriticalText = card.shortCriticalText,
          percent = card.trackPercent,
          phase = card.phase,
          accentColor = card.accentColor,
          segments = card.segments,
          milestones = card.milestones,
          steps = steps,
          hiddenBefore = card.hiddenBefore,
          hiddenAfter = card.hiddenAfter,
          startedAtMs = card.startedAtMs,
          ongoing = card.ongoing,
          timeoutAfterMs = card.timeoutAfterMs,
          onlyAlertOnce = onlyAlertOnce,
          autoCancel = card.autoCancel,
          requestPromotedOngoing = card.requestPromotedOngoing,
          groupId = card.groupId,
          sortKey = card.sortKey,
          contentIntent = contentIntent,
          actions = actions,
          extras = extras,
        ),
      )?.let { return it }
    }

    val collapsed = RemoteViews(context.packageName, R.layout.mighty_live_progress_collapsed)
    val expanded = RemoteViews(context.packageName, R.layout.mighty_live_progress_expanded)
    fillHeader(context, collapsed, card, expanded = false, small = note?.first ?: card.title)
    fillHeader(context, expanded, card, expanded = true, small = card.title)
    fillExpanded(context, expanded, card, note)

    val builder = NotificationCompat.Builder(context, card.channelId)
      .setSmallIcon(smallIcon)
      .setContentTitle(card.stepTitle)
      .setContentText(note?.first ?: card.title)
      .setSubText(card.subText.ifEmpty { null })
      .setColor(card.accentColor)
      .setOngoing(card.ongoing)
      .setOnlyAlertOnce(onlyAlertOnce)
      .setAutoCancel(card.autoCancel)
      .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
      .setCategory(NotificationCompat.CATEGORY_PROGRESS)
      .setGroup(card.groupId)
      .setGroupAlertBehavior(NotificationCompat.GROUP_ALERT_CHILDREN)
      .setSortKey(card.sortKey)
      .setStyle(NotificationCompat.DecoratedCustomViewStyle())
      .setCustomContentView(collapsed)
      .setCustomBigContentView(expanded)
      .setCustomHeadsUpContentView(collapsed)
      .addExtras(extras)
    if (contentIntent != null) builder.setContentIntent(contentIntent)
    for ((title, intent) in actions) builder.addAction(0, title, intent)
    if (card.ongoing && card.timeoutAfterMs > 0L) builder.setTimeoutAfter(card.timeoutAfterMs)
    if (card.startedAtMs > 0L) {
      builder.setWhen(card.startedAtMs)
      builder.setShowWhen(true)
      builder.setUsesChronometer(card.ongoing && card.phase != "waiting")
    }
    return builder.build()
  }

  /** The buttons as the override leaves them: 멈추기·취소 while confirming, only the openers while busy or after an answer. */
  private fun actionsFor(card: LiveCard, override: CardOverride?): List<CardAction> {
    val texts = card.texts
    return when (override?.mode) {
      CardOverride.CONFIRM -> listOf(
        CardAction("stopConfirm", texts.stopConfirm.ifBlank { "Stop" }),
        CardAction("stopCancel", texts.stopCancel.ifBlank { "Cancel" }),
      )
      CardOverride.BUSY -> card.actions.filter { it.id in OPENERS }
      CardOverride.OUTCOME -> if (override?.keepActions == true) card.actions else card.actions.filter { it.id in OPENERS }
      else -> card.actions
    }
  }

  /** The note line and whether it is neutral (what a button did) rather than a question waiting on the user. */
  private fun noteFor(card: LiveCard, override: CardOverride?): Pair<String, Boolean>? = when (override?.mode) {
    CardOverride.CONFIRM -> card.texts.stopPrompt.takeIf(String::isNotBlank)?.let { it to true }
    CardOverride.BUSY -> card.texts.sending.takeIf(String::isNotBlank)?.let { it to true }
    CardOverride.OUTCOME -> override?.text?.takeIf(String::isNotBlank)?.let { it to true }
    else -> card.question.takeIf(String::isNotBlank)?.let { it to false }
  }

  private fun fillHeader(context: Context, views: RemoteViews, card: LiveCard, expanded: Boolean, small: String) {
    val ring = ProgressTrackRenderer.renderRing(
      context, if (expanded) 40f else 32f, card.ringPercent, card.ringText, card.accentColor, card.phase,
    )
    views.setImageViewBitmap(R.id.mighty_live_ring, ring)
    views.setTextViewText(R.id.mighty_live_step_title, card.stepTitle)
    views.setTextViewText(R.id.mighty_live_small, small)
    views.setViewVisibility(R.id.mighty_live_small, if (small.isBlank()) View.GONE else View.VISIBLE)
    val bar = ProgressTrackRenderer.renderBar(
      context, if (expanded) 5f else 4f, expanded, card.bar, card.ringPercent, card.accentColor, card.phase,
    )
    views.setImageViewBitmap(R.id.mighty_live_bar, bar)
  }

  private fun fillExpanded(context: Context, views: RemoteViews, card: LiveCard, note: Pair<String, Boolean>?) {
    val night = ProgressTrackRenderer.isNightMode(context)
    val muted = ProgressTrackRenderer.mutedColor(night)
    val settled = card.phase == "completed" || card.phase == "failed"
    val result = if (settled) card.resultLine else ""

    // What it is doing now, unless the title, the note or the result already says it.
    val content = card.contentLine.takeIf { line ->
      line.isNotBlank() && line != card.stepTitle && line != card.question && line != result && line != note?.first
    }
    views.setTextViewText(R.id.mighty_live_content, content ?: "")
    views.setViewVisibility(R.id.mighty_live_content, if (content == null) View.GONE else View.VISIBLE)

    views.setTextViewText(R.id.mighty_live_note, note?.first ?: "")
    views.setViewVisibility(R.id.mighty_live_note, if (note == null) View.GONE else View.VISIBLE)
    if (note != null) {
      views.setInt(
        R.id.mighty_live_note,
        "setBackgroundResource",
        if (note.second) R.drawable.mighty_live_note_neutral_bg else R.drawable.mighty_live_note_bg,
      )
    }

    // A finished run shows its result and changed files instead of the list.
    val rows = if (card.phase == "completed") emptyList() else card.stepRows
    views.setViewVisibility(R.id.mighty_live_rows, if (rows.isEmpty()) View.GONE else View.VISIBLE)
    for (i in ROW_IDS.indices) {
      val row = rows.getOrNull(i)
      views.setViewVisibility(ROW_IDS[i], if (row == null) View.GONE else View.VISIBLE)
      if (row == null) continue
      val iconAccent = if (row.state == "current") card.accentColor else muted
      views.setImageViewBitmap(ROW_ICON_IDS[i], ProgressTrackRenderer.renderRowIcon(context, row.state, iconAccent))
      val strong = row.state == "current" || row.state == "failed"
      views.setTextViewText(ROW_TEXT_IDS[i], if (strong) bold(row.label) else row.label)
      if (!strong) views.setTextColor(ROW_TEXT_IDS[i], muted)
    }
    val more = if (rows.isEmpty()) "" else card.moreText
    views.setTextViewText(R.id.mighty_live_more, more)
    views.setViewVisibility(R.id.mighty_live_more, if (more.isBlank()) View.GONE else View.VISIBLE)

    views.setTextViewText(R.id.mighty_live_result, result)
    views.setViewVisibility(R.id.mighty_live_result, if (result.isBlank()) View.GONE else View.VISIBLE)
    val files = if (settled) card.changedFiles else emptyList()
    val filesLine = buildList {
      addAll(files)
      if (settled && card.changedMore > 0) add("+${card.changedMore}")
    }.joinToString(" · ")
    views.setTextViewText(R.id.mighty_live_files, filesLine)
    views.setViewVisibility(R.id.mighty_live_files, if (filesLine.isBlank()) View.GONE else View.VISIBLE)
  }

  private fun bold(text: String): CharSequence =
    SpannableString(text).apply { setSpan(StyleSpan(Typeface.BOLD), 0, length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE) }

  private fun resolveSmallIcon(context: Context): Int {
    val pkg = context.packageName
    val res = context.resources
    for (name in listOf("notification_icon", "ic_notification", "ic_stat_mighty")) {
      val found = res.getIdentifier(name, "drawable", pkg)
      if (found != 0) return found
    }
    return R.drawable.ic_mighty_live_status
  }

  /** Opens the card's deep link (the tap, 열기 and 결과 보기); `key` keeps each one's PendingIntent apart. */
  private fun activityIntent(context: Context, card: LiveCard, key: String): PendingIntent? {
    val deepLink = card.deepLink
    val intent = if (deepLink.isNotBlank()) {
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
    return PendingIntent.getActivity(context, stableNotificationId(key), intent, flags)
  }
}
