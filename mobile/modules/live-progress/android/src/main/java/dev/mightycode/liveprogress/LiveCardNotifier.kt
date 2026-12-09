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
 * - The one representative card on Android 16 (API 36+), while running or waiting: `Notification.ProgressStyle` (title =
 *   the current step, text = the task, one segment per step, the status-bar chip, the buttons).
 * - Every other card: `DecoratedCustomViewStyle` with the collapsed (B) and expanded (B + the short step list A) `RemoteViews`.
 *
 * MC-306: several tasks at once. Only one card is a Live Update (one chip): a card waiting on the user first, else the one
 * already promoted, else the one the app updated last. Each computer's cards are a group with a summary, and the summary
 * goes away when the group has one card left. Android 7+ draws a collapsed group from its cards' title and text (not from the
 * summary), so a card's title is the task and its text the state ("3/7 · step", the question, the result), sorted
 * waiting → running → settled by the app's sort key.
 *
 * The payload the app sent is kept in the card's extras, so a button can draw the card again (the 멈출까요? card, what the
 * answer was) without the app, even after its process ended.
 */
internal object LiveCardNotifier {
  private const val EXTRA_PAYLOAD = "dev.mightycode.liveprogress.payload"
  private const val EXTRA_OVERRIDE = "dev.mightycode.liveprogress.override"
  /** When the app last sent the card (a button's redraw keeps it), to pick the representative. */
  private const val EXTRA_UPDATED_AT = "dev.mightycode.liveprogress.updatedAt"
  /** The card was posted as the representative Live Update. */
  private const val EXTRA_PROMOTED = "dev.mightycode.liveprogress.promoted"
  /** The group a summary stands for, what it says and when it was posted (it is posted again only when needed). */
  private const val EXTRA_GROUP = "dev.mightycode.liveprogress.group"
  private const val EXTRA_SUMMARY_SIG = "dev.mightycode.liveprogress.summarySig"
  private const val EXTRA_SUMMARY_AT = "dev.mightycode.liveprogress.summaryAt"
  /** The group summaries' tag, apart from the cards' so `cancelAll` and the card scan tell them apart. */
  const val SUMMARY_TAG = "mighty-live-summary"
  private const val DEFAULT_TAG = "mighty-live"
  /** Lines in a summary (what wearables and Android 6 and lower show). */
  private const val MAX_SUMMARY_LINES = 6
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

  /** A shown card with what its extras keep beside the payload. */
  private class Shown(val card: LiveCard, val override: CardOverride?, val updatedAt: Long, val promoted: Boolean) {
    val key: String get() = keyOf(card.tag, card.id)
  }

  private fun keyOf(tag: String, id: String) = "$tag\u0000$id"

  /**
   * Posts `card` (`fromApp`: the app sent it now; otherwise a button draws it again with `override`), then makes the other
   * cards follow: the representative moves when it must, and the group summaries go up or down. False when the card has no
   * id or the system refused it.
   */
  fun post(context: Context, card: LiveCard, override: CardOverride? = null, fromApp: Boolean = false): Boolean {
    if (card.id.isBlank()) return false
    return try {
      val active = activeCards(context)
      val previous = active.firstOrNull { it.key == keyOf(card.tag, card.id) }
      val updatedAt = if (fromApp || previous == null) System.currentTimeMillis() else previous.updatedAt
      val mine = Shown(card, override, updatedAt, previous?.promoted ?: false)
      val cards = active.filter { it.key != mine.key } + mine
      val representative = representative(cards)
      notifyCard(context, mine, promoted = representative?.key == mine.key, quiet = false)
      follow(context, cards.filter { it.key != mine.key }, representative)
      postSummaries(context, cards)
      true
    } catch (_: SecurityException) {
      false
    } catch (_: Throwable) {
      false
    }
  }

  /** Takes the card away; another card becomes the representative, and its group's summary goes when one card is left. */
  fun cancel(context: Context, id: String, tag: String): Boolean {
    return try {
      NotificationManagerCompat.from(context).cancel(tag, stableNotificationId(id))
      // The system may still list the card for a moment: leave it out by its key.
      val cards = activeCards(context).filter { it.key != keyOf(tag, id) }
      follow(context, cards, representative(cards))
      postSummaries(context, cards)
      true
    } catch (_: Throwable) {
      false
    }
  }

  /** A card the user swiped away: its group may be down to one card (the system tells the app nothing else). */
  fun dismissed(context: Context, id: String, tag: String) {
    try {
      val cards = activeCards(context).filter { it.key != keyOf(tag, id) }
      follow(context, cards, representative(cards))
      postSummaries(context, cards)
    } catch (_: Throwable) {
    }
  }

  /** Takes every card and summary of this module away. */
  fun cancelAll(context: Context): Boolean {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.M) return false
    return try {
      val manager = context.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return false
      for (active in manager.activeNotifications) {
        if (active.tag == DEFAULT_TAG || active.tag == SUMMARY_TAG) manager.cancel(active.tag, active.id)
      }
      true
    } catch (_: Throwable) {
      false
    }
  }

  /** The card shown as (`tag`, `id`), with its override, or null when it is not shown (or was posted by an older module). */
  fun shown(context: Context, id: String, tag: String): Pair<LiveCard, CardOverride?>? {
    val found = activeCards(context).firstOrNull { it.key == keyOf(tag, id) } ?: return null
    return found.card to found.override
  }

  /** The module's shown cards (not the summaries), any tag; empty before Android 6, which cannot list them. */
  private fun activeCards(context: Context): List<Shown> {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.M) return emptyList()
    return try {
      val manager = context.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return emptyList()
      manager.activeNotifications.mapNotNull { active ->
        if (active.packageName != context.packageName || active.tag == SUMMARY_TAG) return@mapNotNull null
        val extras = active.notification.extras
        val card = LiveCard.fromJson(extras.getString(EXTRA_PAYLOAD)) ?: return@mapNotNull null
        if (active.tag != card.tag || active.id != stableNotificationId(card.id)) return@mapNotNull null
        Shown(
          card,
          CardOverride.fromJson(extras.getString(EXTRA_OVERRIDE)),
          extras.getLong(EXTRA_UPDATED_AT, active.postTime),
          extras.getBoolean(EXTRA_PROMOTED, false),
        )
      }
    } catch (_: Throwable) {
      emptyList()
    }
  }

  /**
   * The one card to post as a Live Update, or null (before Android 16, or no card is running or waiting): a card waiting on
   * the user first; among the first kind, the one already promoted stays (the chip does not jump at every update), else the
   * one the app updated last.
   */
  private fun representative(cards: List<Shown>): Shown? {
    if (!ProgressStyleCompat.isApiSupported()) return null
    val candidates = cards.filter { it.card.requestPromotedOngoing }
    if (candidates.isEmpty()) return null
    fun rank(s: Shown) = if (s.card.phase == "waiting") 0 else 1
    val top = candidates.minOf(::rank)
    val first = candidates.filter { rank(it) == top }
    return first.firstOrNull { it.promoted } ?: first.maxByOrNull { it.updatedAt }
  }

  /** Posts again, quietly, each card whose kind (Live Update or not) the representative changed. */
  private fun follow(context: Context, others: List<Shown>, representative: Shown?) {
    for (other in others) {
      val promoted = representative?.key == other.key
      if (other.promoted != promoted) notifyCard(context, other, promoted, quiet = true)
    }
  }

  private fun notifyCard(context: Context, shown: Shown, promoted: Boolean, quiet: Boolean) {
    val card = shown.card
    NotificationManagerCompat.from(context).notify(
      card.tag,
      stableNotificationId(card.id),
      build(context, card, shown.override, promoted, shown.updatedAt, quiet),
    )
  }

  /**
   * One summary per group of two cards or more; a group with one card or none has no summary. A summary is posted again only
   * when what it says changed or half its timeout went by (Android drops an app's updates past a few a second).
   */
  private fun postSummaries(context: Context, cards: List<Shown>) {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.N) return
    val manager = context.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return
    val compat = NotificationManagerCompat.from(context)
    val shown = manager.activeNotifications.filter { it.tag == SUMMARY_TAG }.associate { active ->
      val extras = active.notification.extras
      (extras.getString(EXTRA_GROUP) ?: "") to (extras.getString(EXTRA_SUMMARY_SIG).orEmpty() to extras.getLong(EXTRA_SUMMARY_AT))
    }
    val groups = cards.groupBy { it.card.groupId }
    val now = System.currentTimeMillis()
    for ((groupId, members) in groups) {
      if (members.size < 2) continue
      val summary = summaryFor(members)
      val (sig, at) = shown[groupId] ?: ("" to 0L)
      val stale = summary.timeoutMs > 0L && now - at > summary.timeoutMs / 2
      if (sig != summary.signature || stale) {
        compat.notify(SUMMARY_TAG, stableNotificationId(groupId), buildSummary(context, groupId, members, summary, now))
      }
    }
    for (groupId in shown.keys) {
      if ((groups[groupId]?.size ?: 0) < 2) compat.cancel(SUMMARY_TAG, stableNotificationId(groupId))
    }
  }

  /** What a group's summary says: "작업 3개 · 확인 필요 1" and a line per card, waiting first. */
  private class Summary(val title: String, val lines: List<Pair<String, String>>, val timeoutMs: Long) {
    val signature: String get() = (listOf(title, timeoutMs.toString()) + lines.map { "${it.first}\u0001${it.second}" }).joinToString("\u0000")
  }

  private fun summaryFor(members: List<Shown>): Summary {
    val sorted = members.sortedBy { it.card.sortKey }
    val texts = members.maxByOrNull { it.updatedAt }?.card?.texts ?: sorted.first().card.texts
    val waiting = members.count { it.card.phase == "waiting" }
    val title = buildString {
      append(texts.groupTasks.ifBlank { "{count}" }.replace("{count}", members.size.toString()))
      if (waiting > 0 && texts.groupAttention.isNotBlank()) {
        append(" · ").append(texts.groupAttention.replace("{count}", waiting.toString()))
      }
    }
    val lines = sorted.map { it.card.title.ifBlank { it.card.stepTitle } to stateLine(it.card, noteFor(it.card, it.override)) }
    // With only running cards that time out, the summary times out with the last of them.
    val timeoutMs = if (members.all { it.card.ongoing && it.card.timeoutAfterMs > 0L }) members.maxOf { it.card.timeoutAfterMs } else 0L
    return Summary(title, lines, timeoutMs)
  }

  /** Android 7+ does not draw a summary (it draws the cards' own lines), but it makes the group; wearables and older phones show it. */
  private fun buildSummary(context: Context, groupId: String, members: List<Shown>, summary: Summary, now: Long): Notification {
    val sorted = members.sortedBy { it.card.sortKey }
    val lead = sorted.first().card
    val title = summary.title
    val lines = summary.lines.map { (name, state) ->
      SpannableString("$name  $state").apply { setSpan(StyleSpan(Typeface.BOLD), 0, name.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE) }
    }
    val style = NotificationCompat.InboxStyle().setBigContentTitle(title)
    lines.take(MAX_SUMMARY_LINES).forEach { style.addLine(it) }
    if (lead.subText.isNotBlank()) style.setSummaryText(lead.subText)
    val builder = NotificationCompat.Builder(context, lead.channelId)
      .setSmallIcon(resolveSmallIcon(context))
      .setContentTitle(title)
      .setContentText(lines.joinToString(", ") { it.toString() })
      .setSubText(lead.subText.ifEmpty { null })
      .setColor(lead.accentColor)
      .setStyle(style)
      .setGroup(groupId)
      .setGroupSummary(true)
      .setGroupAlertBehavior(NotificationCompat.GROUP_ALERT_CHILDREN)
      .setOnlyAlertOnce(true)
      .setSilent(true)
      .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
      .setCategory(NotificationCompat.CATEGORY_PROGRESS)
      .setSortKey("0")
      .addExtras(
        Bundle().apply {
          putString(EXTRA_GROUP, groupId)
          putString(EXTRA_SUMMARY_SIG, summary.signature)
          putLong(EXTRA_SUMMARY_AT, now)
        },
      )
    activityIntent(context, "", "summary:$groupId")?.let(builder::setContentIntent)
    if (summary.timeoutMs > 0L) builder.setTimeoutAfter(summary.timeoutMs)
    return builder.build()
  }

  /** The state after the task's name in a collapsed group: the note (the question), the result, else "3/7 · step". */
  private fun stateLine(card: LiveCard, note: Pair<String, Boolean>?): String {
    note?.let { return it.first }
    if (card.phase == "completed" || card.phase == "failed") card.resultLine.takeIf(String::isNotBlank)?.let { return it }
    val step = card.stepTitle
    val count = card.ringText
    return if (count.contains('/') && !step.startsWith(count)) "$count · $step" else step
  }

  /** The step title without the "3/7 · " Android 16 puts in front, where the ring already shows the count. */
  private fun ringedTitle(card: LiveCard): String =
    card.ringText.takeIf(String::isNotBlank)?.let { card.stepTitle.removePrefix("$it · ") } ?: card.stepTitle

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

  private fun build(
    context: Context,
    card: LiveCard,
    override: CardOverride?,
    promoted: Boolean,
    updatedAt: Long,
    quiet: Boolean,
  ): Notification {
    val smallIcon = resolveSmallIcon(context)
    val contentIntent = activityIntent(context, card.deepLink, "tap:${card.id}")
    val actions = actionsFor(card, override).take(MAX_ACTIONS).mapNotNull { action ->
      val intent = if (action.id in OPENERS) {
        activityIntent(context, card.deepLink, "act:${card.id}:${action.id}")
      } else {
        LiveProgressActionReceiver.pendingIntent(context, card, action.id)
      }
      intent?.let { action.title to it }
    }
    val extras = Bundle().apply {
      putString(EXTRA_PAYLOAD, card.toJson())
      if (override != null) putString(EXTRA_OVERRIDE, override.toJson())
      putLong(EXTRA_UPDATED_AT, updatedAt)
      putBoolean(EXTRA_PROMOTED, promoted)
    }
    // A button's redraw, or a card posted again because the representative moved, never sounds again.
    val onlyAlertOnce = card.onlyAlertOnce || override != null || quiet
    val note = noteFor(card, override)

    if (promoted && ProgressStyleCompat.isApiSupported() && card.requestPromotedOngoing) {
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

    // A collapsed group draws each card as its title and text: the task, then its state.
    val builder = NotificationCompat.Builder(context, card.channelId)
      .setSmallIcon(smallIcon)
      .setContentTitle(card.title.ifBlank { card.stepTitle })
      .setContentText(stateLine(card, note))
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
    builder.setDeleteIntent(LiveProgressActionReceiver.dismissIntent(context, card))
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
    views.setTextViewText(R.id.mighty_live_step_title, ringedTitle(card))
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

  /** Opens the deep link (the tap, 열기 and 결과 보기), else the app; `key` keeps each one's PendingIntent apart. */
  private fun activityIntent(context: Context, deepLink: String, key: String): PendingIntent? {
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
