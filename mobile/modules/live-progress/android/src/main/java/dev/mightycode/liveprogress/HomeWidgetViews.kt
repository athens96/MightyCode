package dev.mightycode.liveprogress

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.graphics.Paint
import android.graphics.Typeface
import android.text.SpannableString
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.format.DateFormat
import android.text.style.ForegroundColorSpan
import android.text.style.RelativeSizeSpan
import android.text.style.StyleSpan
import android.util.TypedValue
import android.view.View
import android.widget.RemoteViews
import androidx.core.net.toUri
import java.text.SimpleDateFormat
import java.util.Calendar
import java.util.Date
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.roundToInt

/**
 * MC-475. The layouts the user picks from, all led by what is left of the account limits and by the tasks; cost, models,
 * tokens and the week chart are no longer on the widget.
 *
 * - [PROGRESS] (MC-570, the default): every task with its plan's step bar and n/m, the limits on one line above them.
 * - [LIMITS] (G): the two limits as big remaining percentages with a bar, then the tasks, waiting ones first
 *   with a Reply button.
 * - [RINGS] (H): the limits as rings of what is left in a column on the left, up to three tasks on the right.
 * - [TASKS] (I): two slim limit boxes on top, up to four tasks below.
 *
 * Two cells wide ([COMPACT]) there is one layout for all of them: up to three tasks with their step bars, no header.
 *
 * Every header has a refresh pill with the last update time (or its age once old, MC-432) that asks the app to refresh
 * the widget in the background. Each area opens its own place in the app.
 *
 * MC-432: the app refreshes the widget only while it is open or when the pill is tapped. Old values stay with their age:
 * a limit past its reset time says it was reset, an old measurement is muted with its age, and only the task list (which
 * could show finished work as running) gives way to a refresh line after an hour.
 */
internal class HomeWidgetViews(
  private val context: Context,
  private val snapshot: HomeSnapshot?,
  private val now: Long,
  private val style: String = PROGRESS,
  private val refreshing: Boolean = false,
) {
  private val locale = context.resources.configuration.locales[0]
  private val time = DateFormat.getTimeFormat(context)
  private val date = DateFormat.getMediumDateFormat(context)
  private val day = SimpleDateFormat(DateFormat.getBestDateTimePattern(locale, "MMMd"), locale)
  private val weekday = SimpleDateFormat("EEE", locale)
  private val density = context.resources.displayMetrics.density
  private val primary = context.getColor(R.color.mighty_glance_text)
  private val secondary = context.getColor(R.color.mighty_glance_secondary)
  private val blue = context.getColor(R.color.mighty_glance_blue)
  private val amber = context.getColor(R.color.mighty_glance_amber)
  private val amberStrong = context.getColor(R.color.mighty_glance_amber_strong)
  private val red = context.getColor(R.color.mighty_glance_red)

  companion object {
    const val PROGRESS = "progress"
    const val LIMITS = "limits"
    const val RINGS = "rings"
    const val TASKS = "tasks"
    val STYLES = listOf(PROGRESS, LIMITS, RINGS, TASKS)
    const val WIDE = 290
    /** Narrower than this is a 2-cell widget (MC-570). */
    const val COMPACT = 200

    /** The sizes the launcher picks from, width to height in dp: Android takes 16 at most. The widest keeps the most heights. */
    val SIZES: List<Pair<Int, Int>> =
      listOf(100, 140, 180).map { 110 to it } +
        listOf(100, 128, 160, 200, 250, 316).map { COMPACT to it } +
        listOf(100, 128, 160, 200, 250, 288, 316).map { WIDE to it }

    /** The gaps that cut a step bar into its steps. A longer plan is one unbroken bar. */
    private val GAPS = intArrayOf(
      R.drawable.mighty_glance_steps_2, R.drawable.mighty_glance_steps_3, R.drawable.mighty_glance_steps_4,
      R.drawable.mighty_glance_steps_5, R.drawable.mighty_glance_steps_6, R.drawable.mighty_glance_steps_7,
      R.drawable.mighty_glance_steps_8, R.drawable.mighty_glance_steps_9, R.drawable.mighty_glance_steps_10,
    )

    const val GLANCE = "mightycode://glance"
    const val LIMITS_VIEW = "$GLANCE?view=limits"
    const val LIMITS_HELP = "$GLANCE?view=limits-help"
    const val NEW_REQUEST = "$GLANCE?view=new"
    fun taskLink(key: String) = "$GLANCE?task=$key"
    fun answerLink(key: String) = "$GLANCE?task=$key&answer=1"

    /** Under 10% left a limit counts down to its reset; past 20 hours it gives the day and time instead. */
    private const val LOW = 10
    private const val SHORT = 30
    private const val COUNTDOWN = 20 * 60 * 60_000L

    fun remaining(quota: HomeSnapshot.Quota) = (100 - quota.usedPercent).roundToInt().coerceIn(0, 100)

    /** When a low limit's countdown ("38 min") next changes, so the widget can redraw then. Only fresh limits count down. */
    fun nextTick(snapshot: HomeSnapshot?, now: Long): Long? = snapshot?.quotas?.mapNotNull { quota ->
      val at = quota.resetsAt ?: return@mapNotNull null
      if (remaining(quota) >= LOW || quota.reset(now) || now >= quota.staleAt || at - now >= COUNTDOWN) return@mapNotNull null
      val minutes = ceil((at - now) / 60_000.0).toLong()
      at - (minutes - 1) * 60_000L
    }?.filter { it > now }?.minOrNull()
  }

  private fun text(id: Int) = context.getString(id)
  private fun dp(value: Float) = (value * density).roundToInt()
  private fun RemoteViews.show(id: Int, visible: Boolean) = setViewVisibility(id, if (visible) View.VISIBLE else View.GONE)
  private fun RemoteViews.size(id: Int, sp: Float) = setTextViewTextSize(id, TypedValue.COMPLEX_UNIT_SP, sp)
  private fun RemoteViews.top(id: Int, top: Float, bottom: Float = 0f) = setViewPadding(id, 0, dp(top), 0, dp(bottom))

  private fun open(uri: String): PendingIntent {
    val intent = Intent(Intent.ACTION_VIEW, uri.toUri()).apply {
      setPackage(context.packageName)
      addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
    }
    return PendingIntent.getActivity(context, 0, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
  }

  private fun RemoteViews.link(id: Int, uri: String, description: String) {
    setContentDescription(id, description)
    setOnClickPendingIntent(id, open(uri))
  }

  /** The widget asks the app for fresh values in the background; [MightyHomeWidget] takes the broadcast. */
  private fun RemoteViews.refreshOn(id: Int, description: String) {
    setContentDescription(id, description)
    val intent = Intent(context, MightyHomeWidget::class.java).setAction(MightyHomeWidget.REFRESH)
    setOnClickPendingIntent(id, PendingIntent.getBroadcast(
      context, MightyHomeWidget.REFRESH_REQUEST, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    ))
  }

  /**
   * MC-432: how old a value is: minutes in the first hour, hours for the rest of that day, then "Yesterday" or a date. The
   * clock time is left out so the pill fits a narrow widget at large text; the spoken header still has it.
   */
  private fun ago(at: Long): String {
    val age = (now - at).coerceAtLeast(0)
    val today = HomeSnapshot.startOfDay(now)
    val yesterday = Calendar.getInstance().apply {
      timeInMillis = today
      add(Calendar.DAY_OF_MONTH, -1)
    }.timeInMillis
    return when {
      age < HomeSnapshot.HIDE_AFTER ->
        context.getString(R.string.mighty_glance_minutes_ago, (age / 300_000 * 5).coerceAtLeast(1).toString())
      at >= today -> context.getString(R.string.mighty_glance_hours_ago, (age / HomeSnapshot.HIDE_AFTER).toString())
      at >= yesterday -> text(R.string.mighty_glance_yesterday)
      else -> day.format(Date(at))
    }
  }

  /** The reset moment: a clock time within 20 hours, then the weekday and time, then a short date. */
  private fun resetText(at: Long): String = when {
    at - now < COUNTDOWN -> time.format(Date(at))
    at - now < 6 * 24 * 60 * 60_000L -> "${weekday.format(Date(at))} ${time.format(Date(at))}"
    else -> day.format(Date(at))
  }

  private fun countdown(at: Long): String {
    val minutes = ceil((at - now).coerceAtLeast(0) / 60_000.0).toLong().coerceAtLeast(1)
    return if (minutes < 60) context.getString(R.string.mighty_glance_minutes, minutes.toString())
    else context.getString(R.string.mighty_glance_hours_minutes, (minutes / 60).toString(), (minutes % 60).toString())
  }

  /**
   * The room a size leaves, in dp at the given font scale. Text heights are estimated generously (CJK fallback fonts make
   * a line about 1.45 times the text size), so what is shown always fits; rows go first, then secondary captions.
   */
  private class Fit(val width: Int, val height: Int, scale: Float) {
    val grow = scale.coerceAtLeast(1f)
    val large = scale >= 1.35f
    val wide = width >= WIDE
    val tier = when {
      height < 110 -> 0
      height < 128 -> 1
      height < 160 -> 2
      height < 240 -> 3
      else -> 4
    }
    val padTop = floatArrayOf(6f, 7f, 8f, 12f, 15f)[tier]
    val padBottom = floatArrayOf(6f, 7f, 8f, 12f, 16f)[tier]
    val padSide = if (wide) 18f else 14f
    val pillSp = if (large) 10f else if (tier <= 1) 11f else 12f

    fun line(sp: Float) = sp * grow * 1.45f
    fun digits(sp: Float) = sp * grow * 1.25f

    /** A vertical gap that shrinks with the height: the full one from 240dp, three quarters, a half, then a quarter. */
    fun gap(full: Float) = when (tier) {
      4 -> full
      3 -> full * 0.75f
      2 -> full * 0.5f
      else -> full * 0.25f
    }

    fun header(brand: Boolean, chip: Boolean) =
      maxOf(26f, line(pillSp), if (chip) line(pillSp) + 4f else 0f, if (brand) line(15f) else 0f)

    val row get() = maxOf(40f, line(14f) + line(11f) + 2f)
    /** The blue "+ New request" button and the small pill buttons grow with their text. */
    val button get() = maxOf(34f, line(if (large) 11f else 13f) + 6f)
    val smallButton get() = maxOf(28f, line(if (large) 10f else 12f) + 6f)
    val head get() = maxOf(20f, line(13f))
  }

  private class Budget(var left: Float) {
    fun take(height: Float): Boolean = (height <= left).also { if (it) left -= height }
    fun force(height: Float) {
      left -= height
    }
    fun count(height: Float, max: Int) = floor(left / height).toInt().coerceIn(0, max).also { left -= it * height }
  }

  fun render(height: Int, scale: Float, width: Int = 230): RemoteViews {
    if (width < COMPACT) return compact(Fit(width, height, scale))
    val layout = when (style) {
      PROGRESS -> R.layout.mighty_glance_progress
      RINGS -> R.layout.mighty_glance_rings
      TASKS -> R.layout.mighty_glance_tasks
      else -> R.layout.mighty_glance
    }
    return RemoteViews(context.packageName, layout).apply {
      val data = snapshot
      val fit = Fit(width, height, scale)
      setViewPadding(android.R.id.background, dp(fit.padSide), dp(fit.padTop), dp(fit.padSide), dp(fit.padBottom))
      // Empty space anywhere opens the app's glance screen.
      setOnClickPendingIntent(android.R.id.background, open(GLANCE))
      // A launcher may reapply these actions to the previous layout. Remove old rows even when the new state hides the
      // section, especially after a sharing change or a resize.
      removeAllViews(R.id.glance_rows)
      when (style) {
        RINGS -> {
          removeAllViews(R.id.glance_rings)
          removeAllViews(R.id.glance_rings_row)
        }
        PROGRESS -> Unit
        else -> removeAllViews(R.id.glance_limits)
      }
      val headerHeight = header(data, fit)
      val available = data != null && data.connected > 0
      show(R.id.glance_empty, !available)
      show(R.id.glance_body, available)
      if (data == null || !available) {
        val message = text(if (data != null && data.totalHosts > 0) R.string.mighty_glance_offline else R.string.mighty_glance_setup)
        setTextViewText(R.id.glance_empty, message)
        link(R.id.glance_empty, GLANCE, message)
        return@apply
      }
      val body = height - fit.padTop - fit.padBottom - headerHeight - 3f
      when (style) {
        PROGRESS -> progress(data, fit, Budget(body))
        RINGS -> rings(data, fit, Budget(body))
        TASKS -> tasks(data, fit, Budget(body))
        else -> limits(data, fit, Budget(body))
      }
    }
  }

  /** The brand, the connection chip when a computer is missing, and the refresh pill. Returns the header's height in dp. */
  private fun RemoteViews.header(data: HomeSnapshot?, fit: Fit): Float {
    val brand = text(R.string.mighty_glance_brand)
    setImageViewResource(R.id.glance_icon, context.applicationInfo.icon)
    val hosts = data != null && data.totalHosts > 0
    // Large text needs the whole width for the pill; the spoken header still names the app.
    val showBrand = !hosts || !fit.large
    show(R.id.glance_brand, showBrand)
    show(R.id.glance_icon, showBrand)
    val partial = hosts && data!!.connected < data.totalHosts
    show(R.id.glance_connected, partial)
    show(R.id.glance_refresh, hosts)
    if (data == null || !hosts) {
      link(R.id.glance_header, GLANCE, brand)
      return fit.header(showBrand, false)
    }
    val count = "${data.connected}/${data.totalHosts}"
    setTextViewText(R.id.glance_connected, count)
    size(R.id.glance_connected, fit.pillSp)
    val last = if (data.updatedAt > 0) time.format(Date(data.updatedAt)) else ""
    val old = last.isNotEmpty() && data.stale(now)
    val age = if (old) ago(data.updatedAt) else ""
    val stamp = when {
      refreshing -> text(R.string.mighty_glance_refreshing)
      old -> age
      else -> last
    }
    setTextViewText(R.id.glance_refresh_text, stamp)
    show(R.id.glance_refresh_text, stamp.isNotEmpty())
    size(R.id.glance_refresh_text, fit.pillSp)
    val stalePill = old && !refreshing
    setTextColor(R.id.glance_refresh_text, if (stalePill) amber else secondary)
    setInt(R.id.glance_refresh_icon, "setColorFilter", if (stalePill) amber else secondary)
    setInt(R.id.glance_refresh, "setBackgroundResource", if (stalePill) R.drawable.mighty_glance_pill_stale else R.drawable.mighty_glance_pill)
    val checked = if (last.isNotEmpty()) {
      "${text(R.string.mighty_glance_checked)} ${date.format(Date(data.updatedAt))} $last" + if (old) ", $age" else ""
    } else ""
    val range = "$count ${text(R.string.mighty_glance_connected)}"
    link(R.id.glance_header, GLANCE, "$brand. ${text(R.string.mighty_glance_scope)} $range. $checked")
    refreshOn(R.id.glance_refresh, if (refreshing) stamp else "${text(R.string.mighty_glance_refresh_action)}. $checked")
    return fit.header(showBrand, partial)
  }

  private fun period(quota: HomeSnapshot.Quota) = when (quota.period) {
    "5h" -> text(R.string.mighty_glance_hours)
    "7d" -> text(R.string.mighty_glance_week)
    else -> quota.period
  }

  /** One limit as what is left of it. MC-432: past its reset time it says so; an old measurement is muted with its age. */
  private inner class Limit(quota: HomeSnapshot.Quota, sameAccount: Boolean) {
    val name = if (sameAccount) period(quota) else "${quota.label} ${period(quota)}"
    val left = remaining(quota)
    val reset = quota.reset(now)
    val old = !reset && now >= quota.staleAt
    val low = !reset && !old && left < LOW
    private val muted = reset || old
    val color = when {
      muted -> secondary
      left < LOW -> red
      left < SHORT -> amberStrong
      else -> blue
    }
    val bar = when {
      muted -> R.drawable.mighty_glance_bar_old
      left < LOW -> R.drawable.mighty_glance_bar_red
      left < SHORT -> R.drawable.mighty_glance_bar_amber
      else -> R.drawable.mighty_glance_bar_blue
    }
    val ring = when {
      muted -> R.id.glance_ring_old
      left < LOW -> R.id.glance_ring_low
      left < SHORT -> R.id.glance_ring_warn
      else -> R.id.glance_ring
    }
    val level = if (reset) 0 else left
    val percent = if (reset) "—" else "$left%"
    /** Whether [caption] is the red countdown. */
    val urgent = low && quota.resetsAt != null && quota.resetsAt - now < COUNTDOWN
    val caption = when {
      reset -> text(R.string.mighty_glance_reset_done)
      old -> context.getString(R.string.mighty_glance_as_of, ago(quota.measuredAt))
      urgent -> context.getString(R.string.mighty_glance_resets_in, countdown(quota.resetsAt!!))
      quota.resetsAt != null -> context.getString(R.string.mighty_glance_resets, resetText(quota.resetsAt))
      else -> ""
    }
    /** The ring's short caption: the time alone. */
    val short = when {
      reset -> text(R.string.mighty_glance_reset_done)
      old -> ago(quota.measuredAt)
      urgent -> countdown(quota.resetsAt!!)
      quota.resetsAt != null -> resetText(quota.resetsAt)
      else -> ""
    }
    val title = context.getString(R.string.mighty_glance_left, name)
    val spoken = if (reset) "$name. $caption" else {
      val measured = Date(quota.measuredAt)
      listOf("$title $percent", caption, "${text(R.string.mighty_glance_timestamp)} ${date.format(measured)} ${time.format(measured)}")
        .filter { it.isNotEmpty() }.joinToString(". ")
    }
  }

  private fun limitsOf(data: HomeSnapshot): List<Limit> {
    val same = data.quotas.map { it.label }.distinct().size <= 1
    return data.quotas.map { Limit(it, same) }
  }

  /** What stands in for limits the computer does not send. Null when they are just not shared (the off box says that). */
  private fun limitState(data: HomeSnapshot) = when (data.quotaState) {
    "private" -> null
    "expired" -> text(R.string.mighty_glance_expired)
    else -> text(R.string.mighty_glance_missing)
  }

  private fun offSpoken() = "${text(R.string.mighty_glance_off_title)}. ${text(R.string.mighty_glance_off_body)}"

  /** "38%" with a smaller percent sign. */
  private fun bigPercent(value: String): CharSequence {
    if (!value.endsWith("%")) return value
    return SpannableString(value).apply { setSpan(RelativeSizeSpan(0.55f), value.length - 1, value.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE) }
  }

  private fun bold(value: String): CharSequence =
    SpannableString(value).apply { setSpan(StyleSpan(Typeface.BOLD), 0, value.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE) }

  // ---- Tasks, shared by the layouts ----

  private fun ordered(data: HomeSnapshot) = data.tasks.sortedByDescending { it.waiting }

  private fun RemoteViews.listHead(data: HomeSnapshot, recent: Boolean, chip: Boolean) {
    setTextViewText(R.id.glance_count_line, context.getString(R.string.mighty_glance_tasks, data.active.toString()))
    setTextColor(R.id.glance_count_line, if (recent) primary else secondary)
    val need = context.getString(R.string.mighty_glance_need, data.needsAttention.toString())
    setTextViewText(R.id.glance_need, if (chip) need else "· $need")
    setTextColor(R.id.glance_need, if (recent) amber else secondary)
    show(R.id.glance_need, data.needsAttention > 0)
    val spoken = listOf(
      text(R.string.mighty_glance_list),
      context.getString(R.string.mighty_glance_tasks, data.active.toString()),
      "${text(R.string.mighty_glance_waiting)} ${data.needsAttention}",
    ) + if (recent) emptyList() else listOf(context.getString(R.string.mighty_glance_as_of, ago(data.updatedAt)))
    link(R.id.glance_list_head, GLANCE, spoken.joinToString(". "))
  }

  private fun kindName(kind: String?) = when (kind) {
    "bot" -> R.string.mighty_glance_kind_bot
    "loop" -> R.string.mighty_glance_kind_loop
    "session" -> R.string.mighty_glance_kind_session
    else -> null
  }

  /** MC-430: a hidden title reads "Chat 1", "Bot 1" or "Loop 1", numbered within its kind, instead of "Task 1". */
  private fun titles(rows: List<HomeSnapshot.TaskRow>): List<String> {
    val seen = mutableMapOf<String?, Int>()
    return rows.map { item ->
      val number = (seen[item.kind] ?: 0) + 1
      seen[item.kind] = number
      item.title ?: "${text(kindName(item.kind) ?: R.string.mighty_glance_task)} $number"
    }
  }

  /** Adds up to [count] task rows, waiting ones first. In [RINGS] a waiting row says "Reply ›" under its title instead of a button. */
  private fun RemoteViews.taskRows(data: HomeSnapshot, count: Int, fit: Fit) {
    val items = ordered(data).take(count)
    for ((item, title) in items.zip(titles(items))) {
      val row = RemoteViews(context.packageName, R.layout.mighty_glance_task)
      val kind = kindName(item.kind)
      row.setImageViewResource(R.id.glance_task_dot, when {
        item.waiting -> R.drawable.mighty_glance_dot_amber
        item.kind == "loop" -> R.drawable.mighty_glance_dot_purple
        item.kind == "bot" -> R.drawable.mighty_glance_dot_green
        else -> R.drawable.mighty_glance_dot_blue
      })
      row.setTextViewText(R.id.glance_title, title)
      if (style == RINGS) row.size(R.id.glance_title, 13f)
      val answer = text(R.string.mighty_glance_answer)
      val sub = when {
        item.waiting && style == RINGS -> "$answer ›"
        item.waiting -> text(R.string.mighty_glance_waiting_reply)
        else -> listOfNotNull(item.host, kind?.let(::text)).joinToString(" · ")
      }
      row.setTextViewText(R.id.glance_sub, if (item.waiting) bold(sub) else sub)
      row.setTextColor(R.id.glance_sub, if (item.waiting) amber else secondary)
      row.show(R.id.glance_sub, sub.isNotEmpty())
      val status = text(if (item.waiting) R.string.mighty_glance_waiting else R.string.mighty_glance_running)
      row.link(R.id.glance_task, taskLink(item.key), listOfNotNull(title, item.host, status).joinToString(". "))
      val button = item.waiting && style != RINGS
      row.show(R.id.glance_answer, button)
      if (fit.large) row.size(R.id.glance_answer, 10f)
      if (button) row.link(R.id.glance_answer, answerLink(item.key), "$answer. $title")
      if (item.waiting && style == RINGS) row.link(R.id.glance_sub, answerLink(item.key), "$answer. $title")
      addView(R.id.glance_rows, row)
    }
  }

  /** What stands in for the rows: an old list, or tasks known only by their number. */
  private fun RemoteViews.listLine(data: HomeSnapshot, recent: Boolean) {
    // MC-432: an hour-old list could show finished work as running; the counts stay and this line asks for fresh ones.
    val line = if (recent) context.getString(R.string.mighty_glance_unlisted, data.active.toString()) else text(R.string.mighty_glance_refresh)
    setTextViewText(R.id.glance_stale_line, line)
    if (recent) link(R.id.glance_stale_line, GLANCE, line) else refreshOn(R.id.glance_stale_line, line)
    show(R.id.glance_stale_line, true)
  }

  /**
   * The list the task area shows: rows while they are recent, otherwise a line that refreshes the widget. Tasks
   * known only by their number (MC-567) say so and open the app, since the widget is up to date. Returns the rows
   * shown and, with [moreBelow], whether the "+N more" line under them has room.
   */
  private fun RemoteViews.taskList(data: HomeSnapshot, fit: Fit, budget: Budget, max: Int, moreBelow: Boolean): Pair<Int, Boolean> {
    val recent = data.showTasks(now)
    show(R.id.glance_stale_line, false)
    if (!recent || data.tasks.isEmpty()) {
      if (budget.take(maxOf(24f, fit.line(12f)))) listLine(data, recent)
      return 0 to false
    }
    val limit = minOf(if (fit.large) 2 else max, data.tasks.size)
    var rows = budget.count(fit.row, limit)
    val line = 2f + fit.line(12f)
    var room = false
    if (moreBelow && data.active > rows) {
      room = budget.take(line)
      if (!room && rows > 1) {
        // Rather one row fewer than no "+N more" under a list that keeps going.
        rows -= 1
        budget.left += fit.row
        room = budget.take(line)
      }
    }
    taskRows(data, rows, fit)
    return rows to room
  }

  private fun RemoteViews.more(data: HomeSnapshot, rows: Int, visible: Boolean) {
    val hidden = data.active - rows
    val recent = data.showTasks(now)
    val text = if (recent && rows > 0 && hidden > 0) context.getString(R.string.mighty_glance_more, hidden.toString()) else ""
    setTextViewText(R.id.glance_more, text)
    show(R.id.glance_more, visible && text.isNotEmpty())
    if (text.isNotEmpty()) link(R.id.glance_more, GLANCE, "${text(R.string.mighty_glance_list)}. $text")
  }

  /**
   * No task running: what is standing by, the computers that are not connected, and a button for a new request. The
   * snapshot only has counts, so the lines count computers instead of naming them.
   */
  private fun RemoteViews.idle(data: HomeSnapshot, fit: Fit, budget: Budget, buttonInline: Boolean) {
    show(R.id.glance_idle, true)
    val title = text(R.string.mighty_glance_idle)
    val hostsLine = context.resources.getQuantityString(R.plurals.mighty_glance_ready, data.connected, data.connected.toString())
    val offLine = context.getString(R.string.mighty_glance_hosts_connected, data.connected.toString(), data.totalHosts.toString())
    val button = fit.button
    val hostsH = fit.line(12f) + 4f
    // The title and the button come first; the lines under the title only where they fit.
    val showButton: Boolean
    val showHosts: Boolean
    val first = if (buttonInline) maxOf(fit.line(14f), button) else fit.line(15f)
    if (!budget.take(first)) {
      show(R.id.glance_idle, false)
      return
    }
    if (buttonInline) {
      showButton = true
      showHosts = budget.take(maxOf(0f, fit.line(14f) + hostsH - maxOf(fit.line(14f), button)))
    } else {
      showButton = budget.take(button + 8f)
      showHosts = budget.take(hostsH)
    }
    val showOff = data.connected < data.totalHosts && budget.take(fit.line(12f) + 6f)
    setTextViewText(R.id.glance_idle_hosts, hostsLine)
    show(R.id.glance_idle_hosts, showHosts)
    setTextViewText(R.id.glance_idle_off, offLine)
    show(R.id.glance_idle_off, showOff)
    show(R.id.glance_new, showButton)
    if (fit.large) size(R.id.glance_new, 11f)
    link(R.id.glance_new, NEW_REQUEST, text(R.string.mighty_glance_new).removePrefix("＋").trim())
    val spoken = listOfNotNull(title, hostsLine, offLine.takeIf { data.connected < data.totalHosts })
    link(R.id.glance_idle, GLANCE, spoken.joinToString(". "))
    show(R.id.glance_idle_title, true)
  }

  // ---- MC-570: progress ----

  /** The heights of a step row in dp, with the space above it: [slim] has no line for the computer. */
  private fun stepRow(fit: Fit, slim: Boolean, titleSp: Float): Float =
    maxOf(fit.line(titleSp) + 10f + if (slim) 0f else fit.line(11f) + 1f, if (style == PROGRESS) fit.smallButton else 0f) + stepGap(fit)

  private fun stepGap(fit: Fit) = if (fit.tier <= 1) 4f else 8f

  /** Adds up to [max] tasks with their step bars, waiting ones first. [small] is the 2-cell widget's row: no button, "!" instead. */
  private fun RemoteViews.stepRows(data: HomeSnapshot, max: Int, fit: Fit, slim: Boolean, small: Boolean) {
    val items = ordered(data).take(max)
    for ((item, title) in items.zip(titles(items))) {
      val row = RemoteViews(context.packageName, R.layout.mighty_glance_step)
      row.top(R.id.glance_task, stepGap(fit))
      row.setTextViewText(R.id.glance_title, title)
      if (small) row.size(R.id.glance_title, 13f)
      val waiting = text(R.string.mighty_glance_waiting_reply)
      val place = item.host ?: kindName(item.kind)?.let(::text)
      val sub = if (item.waiting) SpannableString(listOfNotNull(place, waiting).joinToString(" · ")).apply {
        setSpan(ForegroundColorSpan(amber), length - waiting.length, length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
      } else place.orEmpty()
      row.setTextViewText(R.id.glance_sub, sub)
      row.show(R.id.glance_sub, !slim && sub.isNotEmpty())
      val steps = item.steps
      row.show(R.id.glance_bar_box, steps != null)
      if (steps != null) {
        row.setImageViewResource(R.id.glance_bar, if (item.waiting) R.drawable.mighty_glance_step_amber else R.drawable.mighty_glance_step_blue)
        // The steps behind it are full and the one in progress is half full, as on the notification.
        row.setInt(R.id.glance_bar, "setImageLevel", ((steps.step - 0.5f) / steps.total * 10_000).roundToInt())
        val gaps = GAPS.getOrNull(steps.total - 2)
        row.show(R.id.glance_bar_gaps, gaps != null)
        if (gaps != null) row.setImageViewResource(R.id.glance_bar_gaps, gaps)
      }
      val button = item.waiting && !small
      val count = steps?.let { "${it.step}/${it.total}" }
      row.setTextViewText(R.id.glance_count, when {
        item.waiting -> "!"
        else -> count ?: if (small) "" else text(R.string.mighty_glance_running)
      })
      row.setTextColor(R.id.glance_count, if (item.waiting) amber else secondary)
      row.show(R.id.glance_count, !button)
      row.show(R.id.glance_answer, button)
      if (fit.large) row.size(R.id.glance_answer, 10f)
      val answer = text(R.string.mighty_glance_answer)
      if (button) row.link(R.id.glance_answer, answerLink(item.key), "$answer. $title")
      val status = text(if (item.waiting) R.string.mighty_glance_waiting else R.string.mighty_glance_running)
      row.link(
        R.id.glance_task, if (small && item.waiting) answerLink(item.key) else taskLink(item.key),
        listOfNotNull(title, item.host, status, count).joinToString(". "),
      )
      addView(R.id.glance_rows, row)
    }
  }

  /** "5h 38% left", its percentage in the limit's color. */
  private fun limitPart(limit: Limit): CharSequence {
    if (limit.reset) return "${limit.name} ${limit.caption}"
    val whole = context.getString(R.string.mighty_glance_left, "${limit.name} ${limit.percent}")
    val at = whole.lastIndexOf(limit.percent)
    return SpannableString(whole).apply {
      if (at < 0) return@apply
      setSpan(StyleSpan(Typeface.BOLD), at, at + limit.percent.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
      val color = if (limit.color == blue) primary else limit.color
      setSpan(ForegroundColorSpan(color), at, at + limit.percent.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
    }
  }

  private fun RemoteViews.progress(data: HomeSnapshot, fit: Fit, budget: Budget) {
    val limits = limitsOf(data)
    val state = limitState(data)
    val recent = data.showTasks(now)
    val idle = recent && data.active == 0
    val listed = recent && data.tasks.isNotEmpty()
    val lineHeight = fit.line(12f) + fit.gap(8f)
    // The rows come first. The limits' line and then the computers' names give way until three tasks (or all there are) fit.
    val shown = if (fit.large) minOf(2, data.tasks.size) else data.tasks.size
    val want = minOf(3, shown)
    fun rows(line: Boolean, slim: Boolean) =
      floor((budget.left - if (line) lineHeight else 0f) / stepRow(fit, slim, 14f)).toInt().coerceIn(0, shown)
    val choices = listOf(true to false, true to true, false to true)
    val (line, slim) = when {
      listed -> choices.firstOrNull { rows(it.first, it.second) >= want } ?: choices.maxBy { rows(it.first, it.second) }
      idle -> (budget.left - lineHeight >= fit.line(15f) + fit.button + 8f) to true
      else -> (budget.left - lineHeight >= maxOf(24f, fit.line(12f))) to true
    }
    val count = if (listed) rows(line, slim) else 0
    val hidden = if (listed) data.active - count else 0

    show(R.id.glance_limit_area, line)
    if (line) {
      budget.force(lineHeight)
      top(R.id.glance_limit_area, fit.gap(8f))
      if (limits.isNotEmpty()) {
        val parts = SpannableStringBuilder()
        limits.forEachIndexed { i, limit ->
          if (i > 0) parts.append(" · ")
          parts.append(limitPart(limit))
        }
        setTextViewText(R.id.glance_limits_note, parts)
        link(R.id.glance_limit_area, LIMITS_VIEW, limits.joinToString(". ") { it.spoken })
      } else if (state == null) {
        setTextViewText(R.id.glance_limits_note, text(R.string.mighty_glance_off_title))
        link(R.id.glance_limit_area, LIMITS_HELP, offSpoken())
      } else {
        val note = "${text(R.string.mighty_glance_limits)} · $state"
        setTextViewText(R.id.glance_limits_note, note)
        link(R.id.glance_limit_area, LIMITS_VIEW, note)
      }
      show(R.id.glance_off_button, limits.isEmpty() && state == null && hidden == 0)
      setTextViewText(R.id.glance_off_button, "${text(R.string.mighty_glance_how)} ›")
      link(R.id.glance_off_button, LIMITS_HELP, text(R.string.mighty_glance_how))
      val more = context.getString(R.string.mighty_glance_more, hidden.toString())
      show(R.id.glance_more, hidden > 0)
      setTextViewText(R.id.glance_more, more)
      link(R.id.glance_more, GLANCE, "${text(R.string.mighty_glance_list)}. $more")
    } else if (hidden > 0) {
      // No line to say it on: the header counts the tasks instead of naming the app.
      setTextViewText(R.id.glance_brand, context.getString(R.string.mighty_glance_tasks, data.active.toString()))
    }

    show(R.id.glance_idle, false)
    show(R.id.glance_stale_line, false)
    show(R.id.glance_rows, listed)
    when {
      listed -> stepRows(data, count, fit, slim, small = false)
      idle -> idle(data, fit, budget, buttonInline = false)
      budget.take(maxOf(24f, fit.line(12f))) -> listLine(data, recent)
    }
  }

  /**
   * MC-570: the 2-cell widget, the same whatever the layout: the tasks, and one line under them that says how old they are
   * (a tap refreshes), how many more there are, or what is left of the first limit.
   */
  private fun compact(fit: Fit): RemoteViews = RemoteViews(context.packageName, R.layout.mighty_glance_small).apply {
    val data = snapshot
    setViewPadding(android.R.id.background, dp(14f), dp(fit.padTop), dp(14f), dp(fit.padBottom))
    setOnClickPendingIntent(android.R.id.background, open(GLANCE))
    removeAllViews(R.id.glance_rows)
    val available = data != null && data.connected > 0
    show(R.id.glance_empty, !available)
    show(R.id.glance_body, available)
    if (data == null || !available) {
      val message = text(if (data != null && data.totalHosts > 0) R.string.mighty_glance_offline else R.string.mighty_glance_setup)
      setTextViewText(R.id.glance_empty, message)
      link(R.id.glance_empty, GLANCE, message)
      return@apply
    }
    val budget = Budget(fit.height - fit.padTop - fit.padBottom - 3f)
    val recent = data.showTasks(now)
    val idle = recent && data.active == 0
    val listed = recent && data.tasks.isNotEmpty()
    val footHeight = fit.line(12f) + 4f
    val old = data.stale(now)
    show(R.id.glance_idle, idle)
    show(R.id.glance_stale_line, !idle && !listed)
    show(R.id.glance_rows, listed)
    // An old widget always says so.
    var foot = (old || refreshing) && budget.take(footHeight)
    var hidden = 0
    if (idle) {
      setTextViewText(R.id.glance_idle_title, text(R.string.mighty_glance_idle))
      budget.force(2 * fit.line(14f))
      show(R.id.glance_new, budget.take(fit.button + 8f))
      newButton(fit.width - 28f, if (fit.large) 11f else 13f)
      link(R.id.glance_new, NEW_REQUEST, text(R.string.mighty_glance_new).removePrefix("＋").trim())
      link(R.id.glance_idle, GLANCE, text(R.string.mighty_glance_idle))
    } else if (listed) {
      val height = stepRow(fit, slim = true, titleSp = 13f)
      var rows = budget.count(height, minOf(3, data.tasks.size))
      if (!foot && data.active > rows && rows > 1 && budget.left < footHeight) {
        rows -= 1
        budget.left += height
      }
      hidden = data.active - rows
      stepRows(data, rows, fit, slim = true, small = true)
    } else {
      listLine(data, recent)
      budget.force(3 * fit.line(12f))
    }
    foot = foot || budget.take(footHeight)
    val limit = limitsOf(data).firstOrNull()
    val line: CharSequence = when {
      refreshing -> text(R.string.mighty_glance_refreshing)
      old -> "↻ ${ago(data.updatedAt)}"
      hidden > 0 -> context.getString(R.string.mighty_glance_more, hidden.toString())
      limit != null -> limitPart(limit)
      else -> ""
    }
    show(R.id.glance_foot, foot && line.isNotEmpty())
    setTextViewText(R.id.glance_foot, line)
    setTextColor(R.id.glance_foot, if (old && !refreshing) amber else if (hidden > 0 && !refreshing) blue else secondary)
    when {
      old || refreshing -> refreshOn(R.id.glance_foot, "${text(R.string.mighty_glance_refresh_action)}. $line")
      hidden > 0 -> link(R.id.glance_foot, GLANCE, "${text(R.string.mighty_glance_list)}. $line")
      else -> link(R.id.glance_foot, LIMITS_VIEW, limit?.spoken.orEmpty())
    }
  }

  /** "＋ New request" on one line of `room` dp: without its mark, and then in smaller text, where it does not fit. */
  private fun RemoteViews.newButton(room: Float, sp: Float) {
    val label = text(R.string.mighty_glance_new)
    val paint = Paint().apply { typeface = Typeface.DEFAULT_BOLD }
    val most = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, sp, context.resources.displayMetrics)
    fun widest(value: String): Float {
      paint.textSize = 100f
      return (dp(room) - 2 * dp(8f)) * 95f / paint.measureText(value)
    }
    val shown = if (widest(label) >= most) label else label.removePrefix("＋").trim()
    setTextViewText(R.id.glance_new, shown)
    setInt(R.id.glance_new, "setMaxLines", 1)
    setViewPadding(R.id.glance_new, dp(8f), 0, dp(8f), 0)
    setTextViewTextSize(R.id.glance_new, TypedValue.COMPLEX_UNIT_PX, minOf(most, widest(shown)))
  }

  // ---- G: limits ----

  private fun RemoteViews.limits(data: HomeSnapshot, fit: Fit, budget: Budget) {
    val limits = limitsOf(data)
    val shared = limits.isNotEmpty()
    val state = limitState(data)
    val top = fit.gap(12f)
    top(R.id.glance_limit_area, top)
    show(R.id.glance_limits, shared)
    show(R.id.glance_limits_off, !shared && state == null)
    show(R.id.glance_limits_note, !shared && state != null)
    val numberSp = if (fit.large) 16f else floatArrayOf(18f, 18f, 22f, 26f, 30f)[fit.tier]
    val labelSp = if (fit.tier <= 2) 11f else 12f
    val offPad = if (fit.tier <= 2) 6f else 10f
    when {
      shared -> budget.force(top + fit.digits(numberSp))
      state == null -> {
        setViewPadding(R.id.glance_limits_off, dp(12f), dp(offPad), dp(10f), dp(offPad))
        budget.force(top + 2 * offPad + maxOf(fit.line(14f), fit.smallButton))
      }
      else -> budget.force(top + fit.line(12f))
    }

    val recent = data.showTasks(now)
    val idle = recent && data.active == 0
    // The task counts come right after the limits; the divider shrinks before they go.
    val full = fit.gap(13f) + 1f + fit.gap(4f)
    val headHeight = if (idle) maxOf(fit.line(14f), fit.button) else fit.head
    val head = when {
      budget.take(full + headHeight) -> full
      budget.take(3f + headHeight) -> 3f
      else -> null
    }
    show(R.id.glance_divider, head != null)
    if (head != null) {
      if (head == full) top(R.id.glance_divider, fit.gap(13f), fit.gap(4f)) else top(R.id.glance_divider, 1f, 1f)
    }
    val label = shared && budget.take(fit.line(labelSp))
    val bar = shared && budget.take(10f)
    val caption = shared && budget.take(5f + fit.line(labelSp))
    val offBody = !shared && state == null && budget.take(2f + 2 * fit.line(12f))

    if (shared) {
      limits.forEachIndexed { i, limit ->
        val cell = RemoteViews(context.packageName, R.layout.mighty_glance_limit)
        if (i > 0) cell.setViewPadding(R.id.glance_limit, dp(if (fit.wide) 18f else 12f), 0, 0, 0)
        cell.setTextViewText(R.id.glance_label, limit.title)
        cell.size(R.id.glance_label, labelSp)
        cell.show(R.id.glance_label, label)
        cell.setTextViewText(R.id.glance_percent, bigPercent(limit.percent))
        cell.size(R.id.glance_percent, numberSp)
        cell.setTextColor(R.id.glance_percent, limit.color)
        cell.show(R.id.glance_bar_box, bar)
        cell.setImageViewResource(R.id.glance_bar, limit.bar)
        cell.setInt(R.id.glance_bar, "setImageLevel", limit.level * 100)
        cell.setTextViewText(R.id.glance_reset, limit.caption)
        cell.size(R.id.glance_reset, labelSp)
        cell.setTextColor(R.id.glance_reset, if (limit.urgent) red else secondary)
        cell.show(R.id.glance_reset, caption && limit.caption.isNotEmpty())
        addView(R.id.glance_limits, cell)
      }
      link(R.id.glance_limit_area, LIMITS_VIEW, limits.joinToString(". ") { it.spoken })
    } else if (state == null) {
      show(R.id.glance_off_body, offBody)
      setTextViewText(R.id.glance_off_button, text(R.string.mighty_glance_how))
      if (fit.large) size(R.id.glance_off_button, 10f)
      link(R.id.glance_limits_off, LIMITS_HELP, offSpoken())
      link(R.id.glance_off_button, LIMITS_HELP, text(R.string.mighty_glance_how))
      link(R.id.glance_limit_area, LIMITS_HELP, offSpoken())
    } else {
      val note = "${text(R.string.mighty_glance_limits)} · $state"
      setTextViewText(R.id.glance_limits_note, note)
      link(R.id.glance_limit_area, LIMITS_VIEW, note)
    }

    show(R.id.glance_idle, false)
    show(R.id.glance_list_head, head != null && !idle)
    show(R.id.glance_rows, head != null && !idle)
    show(R.id.glance_stale_line, false)
    var rows = 0
    if (head != null && idle) {
      idle(data, fit, budget.also { it.left += headHeight }, buttonInline = true)
    } else if (head != null) {
      listHead(data, recent, chip = false)
      rows = taskList(data, fit, budget, HomeSnapshot.MAX_TASKS, moreBelow = false).first
    }
    more(data, rows, head != null && !idle)
  }

  // ---- H: rings ----

  private fun RemoteViews.rings(data: HomeSnapshot, fit: Fit, budget: Budget) {
    val limits = limitsOf(data)
    val shared = limits.isNotEmpty()
    val state = limitState(data)
    val top = fit.gap(10f)
    setViewPadding(R.id.glance_body, 0, dp(top), 0, 0)
    budget.force(top)
    val height = budget.left
    val label = fit.line(11f) + 2f
    // Two big rings stacked, two small ones stacked, two small ones side by side, then without their captions.
    val big = 2 * (64f + label) + 8f <= height
    val stacked = big || 2 * (46f + label) + 6f <= height
    val labels = stacked || 46f + label <= height
    var used = when {
      big -> 2 * (64f + label)
      stacked -> 2 * (46f + label)
      labels -> 46f + label
      else -> 46f
    }
    val help = !shared && state == null && used + fit.line(11f) + 4f <= height
    if (help) used += fit.line(11f) + 4f
    val container = if (stacked) R.id.glance_rings else R.id.glance_rings_row
    show(R.id.glance_rings, stacked)
    show(R.id.glance_rings_row, !stacked)
    val cells: List<Pair<String, Limit?>> = if (shared) limits.map { it.name to it } else listOf(
      text(R.string.mighty_glance_hours) to null, text(R.string.mighty_glance_week) to null,
    )
    cells.forEachIndexed { i, (name, limit) ->
      val cell = RemoteViews(context.packageName, if (big) R.layout.mighty_glance_ring_large else R.layout.mighty_glance_ring)
      if (i > 0) {
        if (stacked) cell.setViewPadding(R.id.glance_ring_cell, 0, dp(if (big) 8f else 6f), 0, 0)
        else cell.setViewPadding(R.id.glance_ring_cell, dp(4f), 0, 0, 0)
      }
      val visible = limit?.ring ?: R.id.glance_ring_off
      for (id in listOf(R.id.glance_ring, R.id.glance_ring_warn, R.id.glance_ring_low, R.id.glance_ring_old, R.id.glance_ring_off)) {
        cell.show(id, id == visible)
      }
      if (limit != null) cell.setProgressBar(limit.ring, 100, limit.level, false)
      val inner = limit?.percent ?: if (state == null) text(R.string.mighty_glance_off) else "–"
      cell.setTextViewText(R.id.glance_percent, inner)
      cell.setTextColor(R.id.glance_percent, when {
        limit == null -> secondary
        limit.low -> red
        limit.reset || limit.old -> secondary
        else -> primary
      })
      val sp = when {
        limit == null -> if (big) 12f else 10f
        fit.large -> if (big) 12f else 9f
        else -> if (big) 16f else 12f
      }
      cell.size(R.id.glance_percent, sp)
      val caption = if (limit != null && stacked && limit.short.isNotEmpty()) "$name · ${limit.short}" else name
      cell.setTextViewText(R.id.glance_label, caption)
      cell.setTextColor(R.id.glance_label, if (limit?.urgent == true) red else secondary)
      cell.show(R.id.glance_label, labels)
      addView(container, cell)
    }
    show(R.id.glance_off_button, help)
    if (help) {
      setTextViewText(R.id.glance_off_button, "${text(R.string.mighty_glance_how)} ›")
      link(R.id.glance_off_button, LIMITS_HELP, text(R.string.mighty_glance_how))
    }
    when {
      shared -> link(R.id.glance_limit_area, LIMITS_VIEW, limits.joinToString(". ") { it.spoken })
      state == null -> link(R.id.glance_limit_area, LIMITS_HELP, offSpoken())
      else -> link(R.id.glance_limit_area, LIMITS_VIEW, "${text(R.string.mighty_glance_limits)} · $state")
    }

    // The task column has the whole height beside the rings.
    val column = Budget(height)
    val recent = data.showTasks(now)
    val idle = recent && data.active == 0
    show(R.id.glance_idle, false)
    show(R.id.glance_list_head, !idle)
    show(R.id.glance_rows, !idle)
    var rows = 0
    var room = false
    if (idle) {
      idle(data, fit, column, buttonInline = false)
    } else {
      column.force(maxOf(fit.head, fit.line(11f) + 2f))
      listHead(data, recent, chip = true)
      if (fit.large) size(R.id.glance_need, 9f)
      taskList(data, fit, column, 3, moreBelow = true).let { (shown, fits) ->
        rows = shown
        room = fits
      }
    }
    more(data, rows, !idle && room)
  }

  // ---- I: tasks ----

  private fun RemoteViews.tasks(data: HomeSnapshot, fit: Fit, budget: Budget) {
    val limits = limitsOf(data)
    val shared = limits.isNotEmpty()
    val state = limitState(data)
    val top = fit.gap(11f)
    top(R.id.glance_limit_area, top)
    show(R.id.glance_limits, shared)
    show(R.id.glance_limits_off, !shared)
    val percentSp = if (fit.large) 12f else 15f
    val labelSp = if (fit.large) 10f else 11f
    if (shared) {
      budget.force(top + 13f + maxOf(fit.line(labelSp), fit.digits(percentSp)))
    } else {
      budget.force(top + 14f + fit.line(12f) + 4f)
    }
    val recent = data.showTasks(now)
    val idle = recent && data.active == 0
    val gap = fit.gap(10f)
    val head = if (idle) true else budget.take(gap + fit.head)
    top(R.id.glance_divider, if (head && !idle) gap else 0f)
    val bar = shared && budget.take(8f)

    if (shared) {
      limits.forEachIndexed { i, limit ->
        if (i > 0) addView(R.id.glance_limits, RemoteViews(context.packageName, R.layout.mighty_glance_gap))
        val cell = RemoteViews(context.packageName, R.layout.mighty_glance_chip)
        cell.setInt(R.id.glance_limit, "setBackgroundResource", if (limit.low) R.drawable.mighty_glance_box_red else R.drawable.mighty_glance_box)
        cell.setTextViewText(R.id.glance_label, limit.title)
        cell.size(R.id.glance_label, labelSp)
        cell.setTextViewText(R.id.glance_percent, limit.percent)
        cell.size(R.id.glance_percent, percentSp)
        cell.setTextColor(R.id.glance_percent, limit.color)
        cell.show(R.id.glance_bar_box, bar)
        cell.setImageViewResource(R.id.glance_bar, limit.bar)
        cell.setInt(R.id.glance_bar, "setImageLevel", limit.level * 100)
        addView(R.id.glance_limits, cell)
      }
      link(R.id.glance_limit_area, LIMITS_VIEW, limits.joinToString(". ") { it.spoken })
    } else {
      val off = state == null
      setTextViewText(R.id.glance_off_title, if (off) text(R.string.mighty_glance_off_chip) else text(R.string.mighty_glance_limits))
      setTextViewText(R.id.glance_off_body, if (off) text(R.string.mighty_glance_off_short) else state)
      setTextViewText(R.id.glance_off_button, "${text(R.string.mighty_glance_how)} ›")
      show(R.id.glance_off_button, off)
      // Large text keeps the chip and the button; the sentence between them would only show its first letters.
      show(R.id.glance_off_body, !off || !fit.large)
      if (fit.large) {
        size(R.id.glance_off_title, 10f)
        size(R.id.glance_off_button, 10f)
      }
      if (off) {
        link(R.id.glance_limits_off, LIMITS_HELP, offSpoken())
        link(R.id.glance_off_button, LIMITS_HELP, text(R.string.mighty_glance_how))
        link(R.id.glance_limit_area, LIMITS_HELP, offSpoken())
      } else {
        val note = "${text(R.string.mighty_glance_limits)} · $state"
        link(R.id.glance_limits_off, LIMITS_VIEW, note)
        link(R.id.glance_limit_area, LIMITS_VIEW, note)
      }
    }

    show(R.id.glance_idle, false)
    show(R.id.glance_list_head, head && !idle)
    show(R.id.glance_rows, head && !idle)
    var rows = 0
    if (idle) {
      idle(data, fit, budget, buttonInline = false)
    } else if (head) {
      listHead(data, recent, chip = false)
      rows = taskList(data, fit, budget, 4, moreBelow = false).first
    } else {
      show(R.id.glance_stale_line, false)
    }
    more(data, rows, head && !idle)
  }
}
