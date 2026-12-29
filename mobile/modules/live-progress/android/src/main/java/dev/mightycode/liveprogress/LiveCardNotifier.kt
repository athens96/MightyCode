package dev.mightycode.liveprogress

import android.Manifest
import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.graphics.Typeface
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.service.notification.StatusBarNotification
import android.text.SpannableString
import android.text.Spanned
import android.text.style.StyleSpan
import android.view.View
import android.widget.RemoteViews
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.RemoteInput
import androidx.core.content.ContextCompat
import org.json.JSONObject

/**
 * Builds and posts a live card (MC-285), and posts it again as its buttons change it.
 *
 * - The one representative card on Android 16 (API 36+), while running or waiting: `Notification.ProgressStyle` (MC-312:
 *   title = the task, text = "3/7 · step" or the question, one plain segment per step, the time, the status-bar chip, the
 *   buttons).
 * - Every other card: `DecoratedCustomViewStyle` with the collapsed (B) and expanded (B + the short step list A) `RemoteViews`,
 *   the task first and its state under it.
 *
 * MC-306: several tasks at once. Each computer's cards are a group with a summary, and the summary goes away when the group
 * has one card left. Android 7+ draws a collapsed group from its cards' title and text (not from the summary), so a card's
 * title is the task and its text the state ("3/7 · step", the question, the result), sorted waiting → running → settled by
 * the app's sort key.
 *
 * MC-312: a Live Update cannot sit in a group (it is always expanded, on top of the shade). With one running or waiting card,
 * that card is the Live Update. With two or more, none of them is: one digest card is ("작업 3개 진행 중 · 확인 필요 1", the
 * lead task's line and bar, the chip "3개" or "확인 1"), and the cards stay below it in their groups. The lead is a card
 * waiting on the user first, else the one already leading, else the one the app updated last.
 *
 * MC-569: with the app's 상황판 setting two tasks or more are one board instead (`arrange`): the header counts them, each has a
 * line, and the buttons answer the one that waits longest. The digest stays above it for the status-bar chip. The board is not in
 * a group, so Android draws its own view; every task's payload is in its extras. One task alone is its own card either way.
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
  /** The digest Live Update (MC-312): its tag, id and group (a Live Update is never in a group with the cards). */
  private const val DIGEST_TAG = "mighty-live-digest"
  private const val DIGEST_ID = "digest"
  private const val DIGEST_GROUP = "mightycode:live-digest"
  /** What the digest says, when it was posted and the card it leads with (it is posted again only when needed). */
  private const val EXTRA_DIGEST_SIG = "dev.mightycode.liveprogress.digestSig"
  private const val EXTRA_DIGEST_AT = "dev.mightycode.liveprogress.digestAt"
  private const val EXTRA_DIGEST_LEAD = "dev.mightycode.liveprogress.digestLead"
  private const val DEFAULT_TAG = "mighty-live"
  /** The board (MC-569): its tag, id and group, and the tasks on it (a JSON object each). */
  private const val BOARD_TAG = "mighty-live-board"
  private const val BOARD_ID = "board"
  private const val BOARD_GROUP = "mightycode:live-board"
  private const val EXTRA_BOARD = "dev.mightycode.liveprogress.board"
  /** Lines the board has room for. */
  private const val MAX_BOARD_ROWS = 6
  /** How long a finished task keeps its line. */
  private const val BOARD_SETTLED_MS = 60 * 60_000L
  /** With more tasks than this, a running task's card has no expanded view. */
  private const val MAX_FULL_CARDS = 5
  private const val CHANNEL_ATTENTION = "attention"
  private const val CHANNEL_LIVE = "live"
  /** Lines in a summary (what wearables and Android 6 and lower show). */
  private const val MAX_SUMMARY_LINES = 6
  /** Buttons that open the app; every other one goes through `LiveProgressActionReceiver`. */
  private val OPENERS = setOf("open", "result", "next")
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
  private class Shown(
    val card: LiveCard,
    val override: CardOverride?,
    val updatedAt: Long,
    val promoted: Boolean,
    /** It is a line on the board now, not a card of its own. */
    val boarded: Boolean = false,
  ) {
    val key: String get() = keyOf(card.tag, card.id)
    /** It waits for the user: not one just answered, whose run goes on. */
    val waiting: Boolean
      get() = card.phase == "waiting" && override?.mode != CardOverride.BUSY &&
        (override?.mode != CardOverride.OUTCOME || override.keepActions)
    val settled: Boolean get() = card.phase == "completed" || card.phase == "failed"
    /** When it goes away by itself, or null: its own timeout, and an answered question whose run said nothing since. */
    val expiresAt: Long?
      get() = when {
        !card.ongoing -> if (boarded && settled) updatedAt + BOARD_SETTLED_MS else null
        timeoutMs > 0L -> updatedAt + timeoutMs
        else -> null
      }
    val timeoutMs: Long get() = timeoutOf(card, override)
  }

  /** A question's card stays until it is answered; then the run's next update takes it over, or it goes after this long. */
  private const val ANSWERED_MS = 5 * 60_000L

  private fun timeoutOf(card: LiveCard, override: CardOverride?): Long =
    if (card.timeoutAfterMs == 0L && card.ongoing && override?.mode == CardOverride.OUTCOME && !override.keepActions) ANSWERED_MS
    else card.timeoutAfterMs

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
      // A live update only says the run waits; the card already shows what it asks (MC-569).
      if (fromApp && previous != null && card.phase == "waiting" && card.target.requestId.isEmpty() &&
        previous.card.phase == "waiting" && previous.card.target.requestId.isNotEmpty()
      ) {
        return true
      }
      val updatedAt = if (fromApp || previous == null) System.currentTimeMillis() else previous.updatedAt
      val mine = Shown(card, override, updatedAt, previous?.promoted ?: false, previous?.boarded ?: false)
      arrange(context, active.filter { it.key != mine.key } + mine, mine)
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
      arrange(context, activeCards(context).filter { it.key != keyOf(tag, id) }, null)
      true
    } catch (_: Throwable) {
      false
    }
  }

  /** A card the user swiped away: its group may be down to one card (the system tells the app nothing else). */
  fun dismissed(context: Context, id: String, tag: String) {
    try {
      // The whole board: the system may still list it for a moment.
      val cards = if (tag == BOARD_TAG) emptyList() else activeCards(context).filter { it.key != keyOf(tag, id) }
      arrange(context, cards, null)
    } catch (_: Throwable) {
    }
  }

  /** Drops the board's lines whose time is up. */
  fun prune(context: Context) {
    try {
      arrange(context, activeCards(context), null)
    } catch (_: Throwable) {
    }
  }

  /** MC-569: draws the shown tasks as one board or a card each, without a sound. */
  fun setLayout(context: Context, layout: String): Boolean = try {
    val cards = activeCards(context).map {
      Shown(it.card.withLayout(layout), it.override, it.updatedAt, it.promoted, it.boarded)
    }
    if (cards.isNotEmpty()) arrange(context, cards, null)
    true
  } catch (_: Throwable) {
    false
  }

  /** The shown cards still asking about a request (no answer sent or known). */
  fun asking(context: Context): List<LiveCard> =
    activeCards(context).filter { it.waiting && it.card.target.requestId.isNotEmpty() }.map { it.card }

  /**
   * Draws `cards`: a card each (the lone running one as a Live Update, the groups with their summaries), or with the app's
   * 상황판 setting one board. `sent` is the card that changed; everything else is posted without a sound. False when the system
   * refused `sent`.
   */
  private fun arrange(context: Context, cards: List<Shown>, sent: Shown?): Boolean {
    val compat = NotificationManagerCompat.from(context)
    val boardId = stableNotificationId(BOARD_ID)
    val boarded = cards.size >= 2 && cards.maxByOrNull { it.updatedAt }?.card?.layout == LiveCard.BOARD
    if (boarded) {
      if (!postBoard(context, cards, sent)) return false
      for (card in cards) if (!card.boarded) compat.cancel(card.card.tag, stableNotificationId(card.card.id))
      postSummaries(context, emptyList())
      LiveProgressActionReceiver.schedulePrune(context, cards.mapNotNull { onBoard(it).expiresAt }.minOrNull())
    } else {
      val representative = representative(cards)
      val short = cards.size > MAX_FULL_CARDS
      if (sent != null && !notifyCard(context, sent, promoted = representative?.key == sent.key, quiet = false, short = short)) return false
      follow(context, cards.filter { it.key != sent?.key }, representative, short)
      compat.cancel(BOARD_TAG, boardId)
      LiveProgressActionReceiver.schedulePrune(context, null)
      postSummaries(context, cards)
    }
    postDigest(context, cards, boarded)
    return true
  }

  private fun onBoard(shown: Shown) = Shown(shown.card, shown.override, shown.updatedAt, promoted = false, boarded = true)

  /** Takes every card and summary of this module away, but for a card that asks: it is its question's only notification (MC-571). */
  fun cancelAll(context: Context): Boolean {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.M) return false
    return try {
      val manager = context.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return false
      val asking = activeCards(context).filter { it.waiting && it.card.target.requestId.isNotEmpty() }
      val kept = asking.filter { !it.boarded }.map { stableNotificationId(it.card.id) }.toSet()
      for (active in manager.activeNotifications) {
        if (active.tag == SUMMARY_TAG || active.tag == DIGEST_TAG || (active.tag == DEFAULT_TAG && active.id !in kept)) {
          manager.cancel(active.tag, active.id)
        }
      }
      // Draws what is left again, and takes the board away or down to it.
      arrange(context, asking, null)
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
      val now = System.currentTimeMillis()
      val shown = manager.activeNotifications.flatMap { active ->
        if (active.packageName == context.packageName && active.tag == BOARD_TAG) {
          return@flatMap boardCards(active.notification.extras).filter { card -> card.expiresAt?.let { it > now } ?: true }
        }
        listOfNotNull(ownCard(context, active))
      }
      // While cards move on or off the board the system may list one twice for a moment.
      shown.groupBy { it.key }.values.map { same -> same.maxByOrNull { it.updatedAt * 2 + if (it.boarded) 1 else 0 }!! }
    } catch (_: Throwable) {
      emptyList()
    }
  }

  private fun boardCards(extras: Bundle): List<Shown> =
    extras.getStringArray(EXTRA_BOARD).orEmpty().mapNotNull { raw ->
      try {
        val o = JSONObject(raw)
        val card = LiveCard.fromJson(o.optString("card")) ?: return@mapNotNull null
        Shown(card, CardOverride.fromJson(o.optString("override")), o.optLong("at"), promoted = false, boarded = true)
      } catch (_: Throwable) {
        null
      }
    }

  private fun ownCard(context: Context, active: StatusBarNotification): Shown? {
    if (active.packageName != context.packageName || active.tag == SUMMARY_TAG || active.tag == DIGEST_TAG) {
      return null
    }
    val extras = active.notification.extras
    val card = LiveCard.fromJson(extras.getString(EXTRA_PAYLOAD)) ?: return null
    if (active.tag != card.tag || active.id != stableNotificationId(card.id)) return null
    return Shown(
      card,
      CardOverride.fromJson(extras.getString(EXTRA_OVERRIDE)),
      extras.getLong(EXTRA_UPDATED_AT, active.postTime),
      extras.getBoolean(EXTRA_PROMOTED, false),
    )
  }

  /** The cards that would be a Live Update (running or waiting); none before Android 16. */
  private fun liveCandidates(cards: List<Shown>): List<Shown> =
    if (ProgressStyleCompat.isApiSupported()) cards.filter { it.card.requestPromotedOngoing } else emptyList()

  /**
   * The one card to post as a Live Update, or null: before Android 16, with no card running or waiting, or with two or more
   * (the digest stands for them, MC-312).
   */
  private fun representative(cards: List<Shown>): Shown? {
    val candidates = liveCandidates(cards)
    if (candidates.size != 1) return null
    return candidates.first()
  }

  /**
   * The card a digest leads with: a card waiting on the user first; among the first kind, `keep` stays (the line does not
   * jump at every update), else the one the app updated last.
   */
  private fun lead(candidates: List<Shown>, keep: (Shown) -> Boolean): Shown? {
    if (candidates.isEmpty()) return null
    fun rank(s: Shown) = if (s.waiting) 0 else 1
    val top = candidates.minOf(::rank)
    val first = candidates.filter { rank(it) == top }
    return first.firstOrNull(keep) ?: first.maxByOrNull { it.updatedAt }
  }

  /** Posts again, quietly, each card that was on the board or whose kind (Live Update or not) the representative changed. */
  private fun follow(context: Context, others: List<Shown>, representative: Shown?, short: Boolean) {
    for (other in others) {
      val promoted = representative?.key == other.key
      if (other.promoted != promoted || other.boarded) notifyCard(context, other, promoted, quiet = true, short = short)
    }
  }

  // The launcher widget has its own lifecycle. Only posting a notification needs this permission.
  private inline fun NotificationManagerCompat.postIfAllowed(
    context: Context, tag: String, id: Int, notification: () -> Notification,
  ): Boolean {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
      ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
    ) return false
    if (!areNotificationsEnabled()) return false
    notify(tag, id, notification())
    return true
  }

  private fun notifyCard(context: Context, shown: Shown, promoted: Boolean, quiet: Boolean, short: Boolean): Boolean {
    val card = shown.card
    return NotificationManagerCompat.from(context).postIfAllowed(context, card.tag, stableNotificationId(card.id)) {
      build(context, shown, promoted, quiet, short)
    }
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
        compat.postIfAllowed(context, SUMMARY_TAG, stableNotificationId(groupId)) {
          buildSummary(context, groupId, members, summary, now)
        }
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
    val waiting = members.count { it.waiting }
    val title = buildString {
      append(texts.groupTasks.ifBlank { "{count}" }.replace("{count}", members.size.toString()))
      if (waiting > 0 && texts.groupAttention.isNotBlank()) {
        append(" · ").append(texts.groupAttention.replace("{count}", waiting.toString()))
      }
    }
    val lines = sorted.map { it.card.title.ifBlank { it.card.stepTitle } to stateLine(it.card, noteFor(it.card, it.override)) }
    // With only running cards that time out, the summary times out with the last of them.
    val timeoutMs = if (members.all { it.card.ongoing && it.timeoutMs > 0L }) members.maxOf { it.timeoutMs } else 0L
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

  /** What the digest says (MC-312). */
  private class Digest(
    val title: String,
    val content: String,
    val chip: String,
    val subText: String,
    val timeoutMs: Long,
    val lead: Shown,
  ) {
    val signature: String
      get() = listOf(
        title, content, chip, subText, timeoutMs.toString(), lead.key, lead.card.phase, lead.card.bar,
        lead.card.ringPercent.toString(), lead.card.trackPercent.toString(), lead.card.deepLink,
      ).joinToString("\u0000")
  }

  private fun digestFor(live: List<Shown>, previousLead: String?): Digest? {
    val chosen = lead(live) { it.key == previousLead } ?: return null
    val texts = chosen.card.texts
    val count = live.size.toString()
    val waiting = live.count { it.waiting }
    val title = buildString {
      append(texts.digestTitle.ifBlank { texts.groupTasks }.ifBlank { "{count}" }.replace("{count}", count))
      if (waiting > 0 && texts.groupAttention.isNotBlank()) {
        append(" · ").append(texts.groupAttention.replace("{count}", waiting.toString()))
      }
    }
    val leadCard = chosen.card
    val name = leadCard.title.ifBlank { leadCard.stepTitle }
    val content = "$name · ${stateLine(leadCard, noteFor(leadCard, chosen.override))}"
    val chip = if (waiting > 0) {
      texts.digestChipAttention.ifBlank { "{count}" }.replace("{count}", waiting.toString())
    } else {
      texts.digestChip.ifBlank { "{count}" }.replace("{count}", count)
    }
    // The computer and workspace when every task shares them; otherwise each card below says its own.
    val subText = live.map { it.card.subText }.distinct().singleOrNull().orEmpty()
    // With only cards that time out, the digest times out with the last of them.
    val timeoutMs = if (live.all { it.timeoutMs > 0L }) live.maxOf { it.timeoutMs } else 0L
    return Digest(title, content, chip, subText, timeoutMs, chosen)
  }

  /**
   * Posts the digest Live Update while two cards or more run or wait (one on the board), and takes it away otherwise. It is posted again only when
   * what it says changed or half its timeout went by.
   */
  private fun postDigest(context: Context, cards: List<Shown>, boarded: Boolean) {
    val compat = NotificationManagerCompat.from(context)
    val digestId = stableNotificationId(DIGEST_ID)
    val manager = context.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return
    val shown = manager.activeNotifications.firstOrNull { it.tag == DIGEST_TAG && it.id == digestId }?.notification?.extras
    val live = liveCandidates(cards)
    val digest = if (live.size >= if (boarded) 1 else 2) digestFor(live, shown?.getString(EXTRA_DIGEST_LEAD)) else null
    if (digest == null) {
      if (shown != null) compat.cancel(DIGEST_TAG, digestId)
      return
    }
    val now = System.currentTimeMillis()
    val stale = digest.timeoutMs > 0L && now - (shown?.getLong(EXTRA_DIGEST_AT) ?: 0L) > digest.timeoutMs / 2
    if (shown != null && shown.getString(EXTRA_DIGEST_SIG) == digest.signature && !stale) return
    val notification = buildDigest(context, digest, now)
    if (notification == null) {
      if (shown != null) compat.cancel(DIGEST_TAG, digestId)
      return
    }
    compat.postIfAllowed(context, DIGEST_TAG, digestId) { notification }
  }

  private fun buildDigest(context: Context, digest: Digest, now: Long): Notification? {
    val card = digest.lead.card
    return ProgressStyleCompat.buildIfSupported(
      context,
      ProgressStylePayload(
        channelId = card.channelId,
        smallIconRes = resolveSmallIcon(context),
        title = digest.title,
        content = digest.content,
        subText = digest.subText,
        shortCriticalText = digest.chip,
        percent = trackPercentOf(card),
        phase = card.phase,
        accentColor = card.accentColor,
        segments = segmentsOf(card),
        startedAtMs = card.startedAtMs,
        ongoing = true,
        timeoutAfterMs = digest.timeoutMs,
        onlyAlertOnce = true,
        autoCancel = false,
        requestPromotedOngoing = true,
        groupId = DIGEST_GROUP,
        sortKey = "0",
        // A tap opens the task it leads with (the one waiting on the user, when one is).
        contentIntent = activityIntent(context, card.deepLink, "digest"),
        extras = Bundle().apply {
          putString(EXTRA_DIGEST_SIG, digest.signature)
          putLong(EXTRA_DIGEST_AT, now)
          putString(EXTRA_DIGEST_LEAD, digest.lead.key)
        },
      ),
    )
  }

  /**
   * One plain segment per plan step (MC-312), from the card's step code; an older payload or a plan too long for it keeps the
   * segments the app sent.
   */
  private fun segmentsOf(card: LiveCard): List<TrackSegment> {
    val steps = card.bar.length
    if (steps == 0) return card.segments
    val base = 100 / steps
    val extra = 100 % steps
    return List(steps) { i ->
      TrackSegment(base + if (i < extra) 1 else 0, if (card.bar[i] == 'f') Color.parseColor(ProgressTrackRenderer.COLOR_ERR) else card.accentColor)
    }
  }

  /** Where the progress ends on that track: the done steps and half the current one, else the app's marker. */
  private fun trackPercentOf(card: LiveCard): Int = if (card.bar.isEmpty()) card.trackPercent else card.ringPercent

  /** The state after the task's name in a collapsed group: the note (the question), the result, else "3/7 · step". */
  private fun stateLine(card: LiveCard, note: Pair<String, Boolean>?): String {
    note?.let { return it.first }
    // How it ended ("9분 만에 끝났어요 · 파일 4개 바뀜", "4/6에서 멈췄어요"); the result itself is in the expanded card.
    if (card.phase == "completed" || card.phase == "failed") return card.stepTitle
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

  /** The buttons as posted: the openers open the app, the others go through the receiver. */
  private fun buttonsOf(context: Context, card: LiveCard, override: CardOverride?): List<CardButton> =
    actionsFor(card, override).take(MAX_ACTIONS).mapNotNull { action ->
      val intent = if (action.id in OPENERS) {
        activityIntent(context, card.deepLink, "act:${card.id}:${action.id}")
      } else {
        LiveProgressActionReceiver.pendingIntent(context, card, action.id)
      }
      intent?.let { CardButton(action.title, it, reply = action.id == LiveCard.ANSWER_TEXT) }
    }

  private fun NotificationCompat.Builder.addButtons(buttons: List<CardButton>) {
    for (button in buttons) {
      val action = NotificationCompat.Action.Builder(0, button.title, button.intent)
      if (button.reply) {
        action.addRemoteInput(RemoteInput.Builder(LiveProgressActionReceiver.EXTRA_TEXT).setLabel(button.title).build())
      }
      addAction(action.build())
    }
  }

  /**
   * Posts the board (MC-569): in the shade "답 필요 1 · 진행 2 · 완료 1", the question of the task that waits longest, and a line per
   * task; folded, that question, or the running task that leads. Its sound is the changed card's, never another one's.
   */
  private fun postBoard(context: Context, cards: List<Shown>, sent: Shown?): Boolean {
    val live = cards.filter { it.card.ongoing }
    val asking = cards.filter { it.waiting }.minByOrNull { it.updatedAt }
    val lead = asking ?: live.maxByOrNull { it.updatedAt } ?: cards.maxByOrNull { it.updatedAt } ?: return false
    val texts = (sent ?: lead).card.texts
    fun words(template: String, count: Int) =
      if (count > 0 && template.isNotBlank()) template.replace("{count}", count.toString()) else null
    val waiting = cards.count { it.waiting }
    val done = cards.count { it.card.phase == "completed" }
    val failed = cards.count { it.card.phase == "failed" }
    val header = listOfNotNull(
      words(texts.boardWaiting, waiting), words(texts.boardRunning, cards.size - waiting - done - failed),
      words(texts.boardDone, done), words(texts.boardFailed, failed),
    ).joinToString(" · ").ifBlank { cards.size.toString() }
    val rest = words(texts.boardMore, cards.size - 1).orEmpty()
    val note = noteFor(lead.card, lead.override)
    val loud = sent != null && !sent.card.onlyAlertOnce && sent.override == null
    val channel = if (loud) sent!!.card.channelId else if (asking != null) CHANNEL_ATTENTION else CHANNEL_LIVE

    val collapsed = RemoteViews(context.packageName, R.layout.mighty_live_progress_collapsed)
    // A lone settled lead (nothing runs any more) reads as its result.
    fillHeader(context, collapsed, lead.card, expanded = false, small = listOf(stateLine(lead.card, note), rest).filter { it.isNotBlank() }.joinToString(" · "))

    val expanded = RemoteViews(context.packageName, R.layout.mighty_live_board)
    expanded.setTextViewText(R.id.mighty_live_board_title, header)
    val question = if (asking != null) note?.first.orEmpty() else ""
    expanded.setTextViewText(R.id.mighty_live_board_question, question)
    expanded.setViewVisibility(R.id.mighty_live_board_question, if (question.isBlank()) View.GONE else View.VISIBLE)
    expanded.removeAllViews(R.id.mighty_live_board_rows)
    val rows = listOf(lead) + cards.filter { it.key != lead.key }
      .sortedWith(compareBy<Shown>({ if (it.waiting) 0 else if (it.settled) 2 else 1 }, { it.card.sortKey }))
    val shown = if (rows.size > MAX_BOARD_ROWS) rows.take(MAX_BOARD_ROWS - 1) else rows
    for (row in shown) expanded.addView(R.id.mighty_live_board_rows, boardRow(context, row))
    val more = words(texts.boardMore, rows.size - shown.size).orEmpty()
    expanded.setTextViewText(R.id.mighty_live_board_more, more)
    expanded.setViewVisibility(R.id.mighty_live_board_more, if (more.isBlank()) View.GONE else View.VISIBLE)

    val builder = NotificationCompat.Builder(context, channel)
      .setSmallIcon(resolveSmallIcon(context))
      .setContentTitle(header)
      .setContentText("${lead.card.title} · ${stateLine(lead.card, note)}")
      .setColor(lead.card.accentColor)
      .setOngoing(live.isNotEmpty())
      .setOnlyAlertOnce(!loud)
      .setAutoCancel(false)
      .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
      .setCategory(NotificationCompat.CATEGORY_PROGRESS)
      .setGroup(BOARD_GROUP)
      .setSortKey("0")
      .setStyle(NotificationCompat.DecoratedCustomViewStyle())
      .setCustomContentView(collapsed)
      .setCustomBigContentView(expanded)
      .setCustomHeadsUpContentView(collapsed)
      .setDeleteIntent(LiveProgressActionReceiver.dismissIntent(context, LiveCard(mapOf("id" to BOARD_ID, "tag" to BOARD_TAG))))
      .addExtras(
        Bundle().apply {
          putStringArray(
            EXTRA_BOARD,
            cards.map { shownCard ->
              JSONObject().put("card", shownCard.card.toJson()).put("override", shownCard.override?.toJson() ?: "")
                .put("at", shownCard.updatedAt).toString()
            }.toTypedArray(),
          )
        },
      )
    // The board is new to the shade when the second task comes: without this it would sound for a live update.
    if (!loud) builder.setSilent(true)
    activityIntent(context, lead.card.deepLink, "tap:$BOARD_ID")?.let(builder::setContentIntent)
    builder.addButtons(buttonsOf(context, lead.card, lead.override))
    return NotificationManagerCompat.from(context).postIfAllowed(context, BOARD_TAG, stableNotificationId(BOARD_ID)) { builder.build() }
  }

  /** One task's line: its mark, name and "3/7", "✓" or what it waits for; a tap opens it. */
  private fun boardRow(context: Context, shown: Shown): RemoteViews {
    val card = shown.card
    val row = RemoteViews(context.packageName, R.layout.mighty_live_board_row)
    val state = when {
      card.phase == "completed" -> "done"
      card.phase == "failed" -> "failed"
      else -> "current"
    }
    row.setImageViewBitmap(R.id.mighty_live_board_row_icon, ProgressTrackRenderer.renderRowIcon(context, state, card.accentColor))
    val name = card.title.ifBlank { ringedTitle(card) }
    row.setTextViewText(R.id.mighty_live_board_row_title, if (shown.waiting) bold(name) else name)
    val count = card.ringText.takeIf { it.contains('/') || !shown.settled }.orEmpty()
    row.setTextViewText(R.id.mighty_live_board_row_count, count)
    row.setTextColor(R.id.mighty_live_board_row_count, ProgressTrackRenderer.accentText(context, card.accentColor, card.phase))
    activityIntent(context, card.deepLink, "row:${card.id}")?.let { row.setOnClickPendingIntent(R.id.mighty_live_board_row, it) }
    return row
  }

  private fun build(
    context: Context,
    shown: Shown,
    promoted: Boolean,
    quiet: Boolean,
    short: Boolean,
  ): Notification {
    val card = shown.card
    val override = shown.override
    val updatedAt = shown.updatedAt
    val timeoutMs = shown.timeoutMs
    // Off the board it is new to the shade: a quiet one must not sound.
    val silent = quiet && shown.boarded
    val smallIcon = resolveSmallIcon(context)
    val contentIntent = activityIntent(context, card.deepLink, "tap:${card.id}")
    val actions = buttonsOf(context, card, override)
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
      ProgressStyleCompat.buildIfSupported(
        context,
        ProgressStylePayload(
          channelId = card.channelId,
          smallIconRes = smallIcon,
          title = card.title.ifBlank { ringedTitle(card) },
          content = stateLine(card, note),
          subText = card.subText,
          shortCriticalText = card.shortCriticalText,
          percent = trackPercentOf(card),
          phase = card.phase,
          accentColor = card.accentColor,
          segments = segmentsOf(card),
          startedAtMs = card.startedAtMs,
          ongoing = card.ongoing,
          timeoutAfterMs = timeoutMs,
          silent = silent,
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
    // MC-312: the task first, its state under it (the note, how it ended, else the step; the ring shows the count).
    fillHeader(context, collapsed, card, expanded = false, small = note?.first ?: ringedTitle(card))
    fillHeader(context, expanded, card, expanded = true, small = ringedTitle(card))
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
      .setCustomHeadsUpContentView(collapsed)
      .addExtras(extras)
    // MC-569: with many tasks a running one is a line only; one that waits or ended still opens up.
    if (!short || shown.waiting || shown.settled) builder.setCustomBigContentView(expanded)
    if (silent) builder.setSilent(true)
    if (contentIntent != null) builder.setContentIntent(contentIntent)
    builder.setDeleteIntent(LiveProgressActionReceiver.dismissIntent(context, card))
    builder.addButtons(actions)
    if (card.ongoing && timeoutMs > 0L) builder.setTimeoutAfter(timeoutMs)
    if (card.startedAtMs > 0L) {
      builder.setWhen(card.startedAtMs)
      builder.setShowWhen(true)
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
    views.setTextViewText(R.id.mighty_live_step_title, card.title.ifBlank { ringedTitle(card) })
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
