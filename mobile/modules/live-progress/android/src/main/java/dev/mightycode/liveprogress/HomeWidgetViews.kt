package dev.mightycode.liveprogress

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.icu.text.CompactDecimalFormat
import android.text.format.DateFormat
import android.util.TypedValue
import android.view.View
import android.widget.RemoteViews
import androidx.core.net.toUri
import java.text.DecimalFormat
import java.text.DecimalFormatSymbols
import java.util.Date
import kotlin.math.roundToInt

/**
 * MC-431 (option C, usage and limits). Today's cost and its models on the left, the account limits as rings on the right;
 * a tall widget adds a limit alert, the last seven days' cost and the task list. Cost comes first; a computer that sends
 * no cost (an older version) shows tokens instead. Every size shows the same counts.
 *
 * MC-432: the app refreshes the widget only while it is open. Old values stay instead of disappearing: the header says how
 * old they are and a tap opens the app, which refreshes it. Cost keeps its day, a limit past its reset time says so, an old
 * limit is muted with its age, the week moves on at midnight, and only the task list (which could show finished work as
 * running) gives way to a refresh line.
 */
internal class HomeWidgetViews(
  private val context: Context,
  private val snapshot: HomeSnapshot?,
  private val now: Long,
) {
  private val locale = context.resources.configuration.locales[0]
  private val compact = CompactDecimalFormat.getInstance(locale, CompactDecimalFormat.CompactStyle.SHORT)
    .apply { maximumFractionDigits = 1 }
  private val symbols = DecimalFormatSymbols.getInstance(locale)
  private val cents = DecimalFormat("#,##0.00", symbols)
  private val dollars = DecimalFormat("#,##0", symbols)
  private val time = DateFormat.getTimeFormat(context)
  private val date = DateFormat.getMediumDateFormat(context)
  private val day = java.text.SimpleDateFormat(DateFormat.getBestDateTimePattern(locale, "MMMd"), locale)
  private val all = "mightycode://glance"
  private val usage = "$all?view=usage"
  private val amber = context.getColor(R.color.mighty_glance_amber)
  private val blue = context.getColor(R.color.mighty_glance_blue)
  private val secondary = context.getColor(R.color.mighty_glance_secondary)
  private val primary = context.getColor(R.color.mighty_glance_text)

  private fun text(id: Int) = context.getString(id)
  private fun RemoteViews.show(id: Int, visible: Boolean) = setViewVisibility(id, if (visible) View.VISIBLE else View.GONE)
  private fun RemoteViews.size(id: Int, sp: Int) = setTextViewTextSize(id, TypedValue.COMPLEX_UNIT_SP, sp.toFloat())

  private fun RemoteViews.link(id: Int, uri: String, description: String) {
    setContentDescription(id, description)
    val intent = Intent(Intent.ACTION_VIEW, uri.toUri()).apply {
      setPackage(context.packageName)
      addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
    }
    setOnClickPendingIntent(id, PendingIntent.getActivity(
      context, 0, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    ))
  }

  /**
   * MC-432: how old a value is: minutes in the first hour, hours for the rest of that day, then "Yesterday" or a date. The
   * clock time is left out so the header fits a narrow widget at large text; the spoken header still has it.
   */
  private fun ago(at: Long): String {
    val age = (now - at).coerceAtLeast(0)
    val today = HomeSnapshot.startOfDay(now)
    val yesterday = java.util.Calendar.getInstance().apply {
      timeInMillis = today
      add(java.util.Calendar.DAY_OF_MONTH, -1)
    }.timeInMillis
    return when {
      age < HomeSnapshot.HIDE_AFTER ->
        context.getString(R.string.mighty_glance_minutes_ago, (age / 300_000 * 5).coerceAtLeast(1).toString())
      at >= today -> context.getString(R.string.mighty_glance_hours_ago, (age / HomeSnapshot.HIDE_AFTER).toString())
      at >= yesterday -> text(R.string.mighty_glance_yesterday)
      else -> day.format(Date(at))
    }
  }

  /** US dollars as the agents report them: cents below $1,000, whole dollars above. */
  private fun money(usd: Double) = "$" + (if (usd >= 1000) dollars else cents).format(usd)

  /**
   * MC-473: the sizes are decided by what fits, not by the text size alone. Text up to [LARGE_TEXT] keeps the C2
   * composition wherever it fits: each text block is [grow] times its 1x height, so a size behaves as the 1x size [fit]
   * and the heights the rows and the spare space are counted in grow with the text. Only large text shrinks the widget.
   */
  private class Layout(width: Int, private val height: Int, val scale: Float) {
    val largeText = scale >= LARGE_TEXT
    val grow = scale.coerceIn(1f, LARGE_TEXT)
    // Large text keeps the 1x thresholds with its own reduced composition.
    private val fit = if (largeText) height.toFloat() else height / grow
    val tight = fit < 128 || largeText
    val wide = width >= WIDE
    val tall = fit >= 250
    val rings = if (wide && !largeText) 2 else 1
    val bigRing = tall && !largeText
    val ringLabel = fit >= 110 && !largeText
    // The note under a ring widens its column; on a narrow widget enlarged text then leaves the counts beside it no room.
    val ringReset = fit >= 128 && !largeText && width / grow >= 200
    // MC-436: room for the one line under the summary that says where to turn shared limits on.
    val hint = fit >= 150 && wide && !largeText
    // Large text stacks the amount and the activity line; below 160dp the label above them no longer fits.
    val todayLabel = !(largeText && height < 160)
    val models = when {
      largeText -> 0
      tall -> 2
      fit >= 128 -> if (wide) 2 else 1
      fit >= 110 && wide -> 1
      else -> 0
    }
    val padding = when {
      fit < 128 -> 1
      tight || fit < 220 -> 3
      else -> 8
    }

    /** A height measured at 1x as it is at this text size. */
    fun dp(value: Int) = value * grow

    // The alert line and the week chart take two task rows, so only the tallest sizes show them, and only with a row left.
    val extras = !largeText && height >= 316 &&
      2 * padding + dp(HEADER + ALERT + SUMMARY + WEEK + LIST_TITLE + ROW) <= height

    /** As many task rows as the height left under the header, the summary, the alert, the chart and the list title holds. */
    fun rows(alert: Boolean, week: Boolean, hint: Boolean = false) = when {
      largeText -> if (!tall) 0 else if (height >= 300) 2 else 1
      // MC-436: from 160dp (at 1x) a row shows wherever one fits, so a 4×2 widget is not half empty.
      fit < LIST -> 0
      else -> {
        val used = dp(HEADER + SUMMARY + (if (alert) ALERT else 0) + (if (hint) HINT else 0) + (if (week) WEEK else 0) + LIST_TITLE)
        val rows = ((height - 2 * padding - used) / dp(ROW)).toInt()
        if (tall) rows.coerceIn(1, HomeSnapshot.MAX_TASKS) else rows.coerceIn(0, HomeSnapshot.MAX_TASKS)
      }
    }

    /** Every size with a list, up to large text, spreads the height it leaves free. */
    fun roomy() = !largeText && fit >= LIST

    /**
     * MC-436: the height in dp a list of [rows] rows leaves free. A short list hands the rest to the alert line and the
     * week chart before the gaps spread what is still left.
     */
    fun spare(rows: Int, hint: Boolean): Float =
      if (!roomy()) 0f
      else height - 2 * padding - dp(HEADER + SUMMARY + (if (hint) HINT else 0) + LIST_TITLE + rows * ROW)
  }

  companion object {
    const val WIDE = 290
    /** MC-473: from this system text size on, the widget shows its reduced composition. */
    const val LARGE_TEXT = 1.35f
    /** The widest a ring's note may be in dp: its maxWidth. */
    private const val RING_NOTE = 84f
    private const val LIST = 160
    private const val GAP = 12
    private const val HEADER = 22
    private const val SUMMARY = 96
    private const val ALERT = 17
    private const val HINT = 15
    private const val WEEK = 48
    private const val LIST_TITLE = 31
    private const val ROW = 40
    private val GAPS = intArrayOf(R.id.glance_gap_top, R.id.glance_gap_middle, R.id.glance_gap_bottom)
    private val BARS = intArrayOf(
      R.id.glance_bar_0, R.id.glance_bar_1, R.id.glance_bar_2, R.id.glance_bar_3,
      R.id.glance_bar_4, R.id.glance_bar_5, R.id.glance_bar_6,
    )
  }

  fun render(height: Int, scale: Float, width: Int = 230) = RemoteViews(context.packageName, R.layout.mighty_glance).apply {
    val data = snapshot
    val available = data != null && data.connected > 0
    val brand = text(R.string.mighty_glance_brand)
    val layout = Layout(width, height, scale)
    val largeText = layout.largeText
    val density = context.resources.displayMetrics.density
    val horizontal = (13 * density).roundToInt()
    val vertical = (layout.padding * density).roundToInt()
    setViewPadding(android.R.id.background, horizontal, vertical, horizontal, vertical)
    setImageViewResource(R.id.glance_icon, context.applicationInfo.icon)
    show(R.id.glance_empty, !available)
    show(R.id.glance_summary, available)
    show(R.id.glance_tasks, false)
    show(R.id.glance_week, false)
    show(R.id.glance_limit_alert, false)
    show(R.id.glance_limit_hint, false)
    for (gap in GAPS) show(gap, false)
    // A launcher may reapply these actions to the previous layout. Remove old rows even when the
    // new state hides the section, especially after a sharing change or widget resize.
    removeAllViews(R.id.glance_models)
    removeAllViews(R.id.glance_quotas)
    removeAllViews(R.id.glance_rows)
    val hasHosts = data != null && data.totalHosts > 0
    show(R.id.glance_connected, hasHosts)
    show(R.id.glance_time, hasHosts)
    show(R.id.glance_brand, !hasHosts || !largeText)
    show(R.id.glance_icon, !hasHosts || !largeText)
    if (data != null && hasHosts) {
      val count = "${data.connected}/${data.totalHosts}"
      val range = "$count ${text(R.string.mighty_glance_connected)}"
      val last = if (data.updatedAt > 0) time.format(Date(data.updatedAt)) else ""
      // MC-432: an old snapshot shows its age and a refresh mark; the header opens the app, which redraws the widget.
      val old = last.isNotEmpty() && data.stale(now)
      val age = if (old) ago(data.updatedAt) else ""
      // Prioritize the clock (or the age) on a launcher's minimum width. TalkBack retains the full context.
      val stamp = if (old) "$age ↻" else last
      val shortHeader = largeText && height < 110
      setTextViewText(R.id.glance_connected, if (largeText || old || !layout.wide) count else range)
      size(R.id.glance_connected, if (shortHeader) 9 else 11)
      setTextColor(R.id.glance_connected, if (data.connected < data.totalHosts) amber else secondary)
      setTextViewText(R.id.glance_time, stamp)
      size(R.id.glance_time, if (shortHeader || (largeText && old)) 9 else 11)
      setTextColor(R.id.glance_time, if (old) amber else secondary)
      val checked = if (last.isNotEmpty()) {
        "${text(R.string.mighty_glance_checked)} ${date.format(Date(data.updatedAt))} $last" + if (old) ", $age" else ""
      } else ""
      link(R.id.glance_header, all, "$brand. ${text(R.string.mighty_glance_scope)} $range. $checked")
    } else {
      link(R.id.glance_header, all, brand)
    }
    if (data == null || !available) {
      val message = text(if (hasHosts) R.string.mighty_glance_unavailable else R.string.mighty_glance_setup)
      setTextViewText(R.id.glance_empty, message)
      link(R.id.glance_empty, all, message)
      return@apply
    }
    today(data, layout)
    activity(data, layout)
    val quotas = data.quotas
    val hint = rings(data, quotas, layout)
    // MC-436: the tallest sizes always show the alert and the chart; a shorter one shows them when the tasks leave room.
    val listed = if (data.showTasks(now)) data.tasks.size.coerceIn(1, HomeSnapshot.MAX_TASKS) else 1
    var spare = layout.spare(listed, hint)
    val week = (layout.extras || spare >= layout.dp(WEEK)) && week(data)
    if (week && !layout.extras) spare -= layout.dp(WEEK)
    val alert = (layout.extras || spare >= layout.dp(ALERT)) && limitAlert(quotas)
    val rows = layout.rows(alert, week, hint)
    if (rows > 0) taskRows(data, rows, largeText)
    // Weighted gaps measure the content without the height limit, so they show only when the content leaves room.
    val shown = if (rows > 0) minOf(rows, listed) else 0
    val left = layout.spare(shown, hint) - layout.dp((if (week) WEEK else 0) + (if (alert) ALERT else 0) - (if (rows == 0) LIST_TITLE else 0))
    if (layout.roomy() && left >= GAP) for (gap in GAPS) show(gap, true)
  }

  /** The reset moment as a clock time today or a short date, never a countdown that goes stale between updates. */
  private fun resetText(at: Long): String =
    if (at - now < 20 * 60 * 60_000L) time.format(Date(at)) else day.format(Date(at))

  private fun period(quota: HomeSnapshot.Quota) = when (quota.period) {
    "5h" -> text(R.string.mighty_glance_hours)
    "7d" -> text(R.string.mighty_glance_week)
    else -> quota.period
  }

  private fun RemoteViews.today(value: HomeSnapshot, layout: Layout) {
    val showCost = value.showCost()
    val showTokens = !showCost && value.showTokens()
    val known = showCost || showTokens
    // MC-432: after the computer's midnight the amount is the last day's, so it says which day it was.
    val dayWord = when (value.daysBehind(now)) {
      0 -> null
      1 -> text(R.string.mighty_glance_yesterday)
      else -> day.format(Date(value.updatedAt))
    }
    val costName = dayWord?.let { context.getString(R.string.mighty_glance_cost_on, it) } ?: text(R.string.mighty_glance_cost)
    val roomy = layout.wide && !layout.largeText
    val label = when {
      showCost -> if (roomy) costName else dayWord ?: text(R.string.mighty_glance_cost_short)
      dayWord != null -> dayWord
      layout.largeText -> text(R.string.mighty_glance_today_short)
      else -> text(R.string.mighty_glance_today)
    }
    val amount = when {
      showCost -> money(requireNotNull(value.cost))
      showTokens -> compact.format(value.tokens)
      else -> text(R.string.mighty_glance_unavailable)
    }
    setTextViewText(R.id.glance_today_label, label)
    show(R.id.glance_today_label, layout.todayLabel)
    size(R.id.glance_today_label, if (layout.largeText) 10 else 11)
    setTextViewText(R.id.glance_tokens, amount)
    val numberSize = if (layout.largeText) 14 else if (layout.tight) 18 else if (layout.bigRing) 26 else 22
    size(R.id.glance_tokens, if (!known) 13 else if (amount.length > 7) minOf(16, numberSize) else numberSize)
    show(R.id.glance_unit, showTokens && layout.wide && !layout.largeText)
    val units = text(R.string.mighty_glance_tokens)
    val spoken = mutableListOf(
      when {
        showCost -> "$costName $amount"
        showTokens -> "${dayWord ?: text(R.string.mighty_glance_today)}. ${value.tokens} $units"
        else -> "${text(R.string.mighty_glance_today)}. $amount"
      },
    )
    if (value.stale(now)) spoken += context.getString(R.string.mighty_glance_as_of, ago(value.updatedAt))
    val models = if (known) value.models.take(layout.models) else emptyList()
    show(R.id.glance_models, models.isNotEmpty())
    for (model in models) {
      val row = RemoteViews(context.packageName, R.layout.mighty_glance_metric)
      val cost = model.cost
      val share = if (showCost && cost != null) money(cost) else compact.format(model.tokens)
      row.setTextViewText(R.id.glance_label, model.label)
      row.setTextViewText(R.id.glance_amount, share)
      addView(R.id.glance_models, row)
      spoken += if (showCost && cost != null) "${model.label} $share" else "${model.label} ${model.tokens} $units"
    }
    link(R.id.glance_today, usage, spoken.joinToString(". "))
  }

  private fun RemoteViews.activity(value: HomeSnapshot, layout: Layout) {
    // MC-432: the counts stay after the task list gives way; muted once they are older than the list.
    val recent = value.showTasks(now)
    setTextViewText(R.id.glance_active_label, text(R.string.mighty_glance_tasks_tiny))
    setTextViewText(R.id.glance_count, value.active.toString())
    setTextColor(R.id.glance_count, if (recent) primary else secondary)
    // Large text keeps only the amber number; the spoken label below still says what it counts.
    val waiting = if (layout.largeText) value.needsAttention.toString()
      else context.getString(R.string.mighty_glance_waiting_tiny, value.needsAttention.toString())
    setTextViewText(R.id.glance_waiting, waiting)
    setTextColor(R.id.glance_waiting, if (recent) amber else secondary)
    show(R.id.glance_waiting, value.needsAttention > 0)
    size(R.id.glance_active_label, if (layout.largeText) 10 else 11)
    size(R.id.glance_count, if (layout.largeText) 10 else 12)
    size(R.id.glance_waiting, if (layout.largeText) 10 else 11)
    val running = "${text(R.string.mighty_glance_running)} ${value.active - value.needsAttention}"
    val attention = "${text(R.string.mighty_glance_waiting)} ${value.needsAttention}"
    val spoken = text(R.string.mighty_glance_active) + " ${value.active}. $running. $attention" +
      if (recent) "" else ". ${context.getString(R.string.mighty_glance_as_of, ago(value.updatedAt))}"
    link(R.id.glance_activity, all, spoken)
  }

  /**
   * Each limit keeps its own source and age. Limits are never combined across login profiles or computers. MC-436 (C2):
   * limits the computer does not send keep their place as empty rings (a dash, the period, "Off"), so the widget keeps
   * its shape; one line under the summary says where to turn sharing on. Returns whether that line is shown.
   */
  private fun RemoteViews.rings(value: HomeSnapshot, quotas: List<HomeSnapshot.Quota>, layout: Layout): Boolean {
    val spoken = mutableListOf<String>()
    val shown = quotas.take(layout.rings)
    show(R.id.glance_quotas, true)
    val used = text(R.string.mighty_glance_used)
    var hint = false
    if (shown.isEmpty()) {
      val unshared = value.quotaState == "private"
      val state = text(when (value.quotaState) {
        "private" -> R.string.mighty_glance_off
        "unavailable" -> R.string.mighty_glance_missing
        else -> R.string.mighty_glance_expired
      })
      val note = if (layout.ringReset) ringNote(state, layout) else null
      for (name in listOf(text(R.string.mighty_glance_hours), text(R.string.mighty_glance_week)).take(layout.rings)) {
        val cell = RemoteViews(context.packageName, if (layout.bigRing) R.layout.mighty_glance_ring_large else R.layout.mighty_glance_ring)
        for (id in listOf(R.id.glance_ring, R.id.glance_ring_warn, R.id.glance_ring_old)) cell.show(id, id == R.id.glance_ring_old)
        cell.setProgressBar(R.id.glance_ring_old, 100, 0, false)
        cell.setTextViewText(R.id.glance_percent, "–")
        cell.setTextColor(R.id.glance_percent, secondary)
        if (layout.largeText) cell.size(R.id.glance_percent, 9)
        cell.setTextViewText(R.id.glance_label, name)
        cell.show(R.id.glance_label, layout.ringLabel)
        cell.setTextViewText(R.id.glance_reset, note ?: state)
        cell.setTextColor(R.id.glance_reset, secondary)
        cell.setInt(R.id.glance_reset, "setMaxLines", if (note?.contains('\n') == true) 2 else 1)
        cell.show(R.id.glance_reset, note != null)
        addView(R.id.glance_quotas, cell)
      }
      // MC-430: limits the computer does not share say where to turn them on, not just "not shared".
      val line = if (unshared) text(R.string.mighty_glance_share_hint) else "$used · $state"
      if (unshared && layout.hint) {
        setTextViewText(R.id.glance_limit_hint, line)
        show(R.id.glance_limit_hint, true)
        link(R.id.glance_limit_hint, usage, line)
        hint = true
      }
      spoken += line
    }
    val notes = shown.map { quota ->
      when {
        quota.reset(now) -> text(R.string.mighty_glance_reset_done)
        now >= quota.staleAt -> ago(quota.measuredAt)
        quota.resetsAt != null -> context.getString(R.string.mighty_glance_resets, resetText(quota.resetsAt))
        else -> ""
      }
    }
    // MC-473: the notes show under every ring or under none, and only where each one fits whole at this text size.
    val fitted = notes.map { if (layout.ringReset) ringNote(it, layout) else null }
    val noted = layout.ringReset && fitted.all { it != null }
    shown.forEachIndexed { index, quota ->
      val cell = RemoteViews(context.packageName, if (layout.bigRing) R.layout.mighty_glance_ring_large else R.layout.mighty_glance_ring)
      val percent = quota.usedPercent.roundToInt()
      // MC-432: past its reset time the old percentage no longer holds; an old measurement is muted with its age.
      val reset = quota.reset(now)
      val old = !reset && now >= quota.staleAt
      val warn = !reset && !old && percent >= 80
      val ring = when {
        warn -> R.id.glance_ring_warn
        old -> R.id.glance_ring_old
        else -> R.id.glance_ring
      }
      for (id in listOf(R.id.glance_ring, R.id.glance_ring_warn, R.id.glance_ring_old)) cell.show(id, id == ring)
      cell.setProgressBar(ring, 100, if (reset) 0 else percent, false)
      cell.setTextViewText(R.id.glance_percent, if (reset) "—" else "$percent%")
      cell.setTextColor(R.id.glance_percent, if (warn) amber else if (reset || old) secondary else blue)
      if (layout.largeText) cell.size(R.id.glance_percent, 9)
      val name = "${quota.label} ${period(quota)}"
      cell.setTextViewText(R.id.glance_label, name)
      cell.show(R.id.glance_label, layout.ringLabel)
      val note = notes[index]
      val shownNote = fitted[index] ?: note
      cell.setTextViewText(R.id.glance_reset, shownNote)
      cell.setTextColor(R.id.glance_reset, secondary)
      cell.setInt(R.id.glance_reset, "setMaxLines", if (shownNote.contains('\n')) 2 else 1)
      cell.show(R.id.glance_reset, noted && note.isNotEmpty())
      addView(R.id.glance_quotas, cell)
      val measured = Date(quota.measuredAt)
      spoken += if (reset) "$name. $note" else {
        val marker = if (old) context.getString(R.string.mighty_glance_as_of, note) else text(R.string.mighty_glance_usedshort)
        val reach = if (old) "" else " $note."
        "$name. $used $percent% $marker.$reach ${text(R.string.mighty_glance_timestamp)} ${date.format(measured)} ${time.format(measured)}"
      }
    }
    link(R.id.glance_usage, usage, spoken.joinToString(". "))
    return hint
  }

  /**
   * MC-473: [note] as it fits under a ring (10sp, at most [RING_NOTE] dp wide) at this text size: on one line, or broken
   * at a space onto two when enlarged text no longer fits it on one and the summary beside the rings is tall enough to
   * take the second line; null when it does not fit whole.
   */
  private fun ringNote(note: String, layout: Layout): String? {
    val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply {
      typeface = android.graphics.Typeface.create("sans-serif-medium", android.graphics.Typeface.NORMAL)
      textSize = 10 * maxOf(layout.scale, 1f)
    }
    fun fits(line: String) = paint.measureText(line) <= RING_NOTE
    if (fits(note)) return note
    if (layout.grow <= 1f || layout.models < 2) return null
    // Korean would otherwise break inside a word ("초기 / 화"); break at the space that gives the most even lines instead.
    return note.indices.filter { note[it] == ' ' }
      .map { note.substring(0, it) to note.substring(it + 1) }
      .filter { (first, second) -> fits(first) && fits(second) }
      .minByOrNull { (first, second) -> maxOf(paint.measureText(first), paint.measureText(second)) }
      ?.let { (first, second) -> "$first\n$second" }
  }

  /** A fresh limit at 80% or more gets a line of its own on a tall widget. */
  private fun RemoteViews.limitAlert(quotas: List<HomeSnapshot.Quota>): Boolean {
    val quota = quotas.filter { now < it.staleAt && !it.reset(now) && it.usedPercent >= 80 }.maxByOrNull { it.usedPercent } ?: return false
    val percent = quota.usedPercent.roundToInt().toString()
    val line = quota.resetsAt?.let {
      context.getString(R.string.mighty_glance_limit_alert, quota.label, period(quota), percent, resetText(it))
    } ?: "${quota.label} ${period(quota)} $percent%"
    setTextViewText(R.id.glance_limit_alert, line)
    show(R.id.glance_limit_alert, true)
    link(R.id.glance_limit_alert, usage, line)
    return true
  }

  /**
   * The last seven days' cost, today highlighted. Bar heights are relative to the week's largest day. MC-432: after the
   * computer's midnight the days move left and the days not seen yet (today last) are dashed outlines.
   */
  private fun RemoteViews.week(value: HomeSnapshot): Boolean {
    val days = value.week ?: return false
    if (!value.showCost()) return false
    val behind = value.daysBehind(now)
    if (behind >= days.size) return false
    val known = days.drop(behind)
    val top = known.maxOrNull()?.takeIf { it > 0 } ?: 1.0
    BARS.forEachIndexed { i, bar ->
      val usd = known.getOrNull(i)
      if (usd == null) {
        setImageViewResource(bar, R.drawable.mighty_glance_bar_empty)
      } else {
        setImageViewResource(bar, if (behind == 0 && i == known.lastIndex) R.drawable.mighty_glance_bar_today else R.drawable.mighty_glance_bar)
        setInt(bar, "setImageLevel", ((usd / top) * 10_000).roundToInt().coerceIn(300, 10_000))
      }
    }
    show(R.id.glance_week, true)
    val unknown = text(R.string.mighty_glance_unavailable)
    val spoken = BARS.indices.map { i ->
      val amount = known.getOrNull(i)?.let(::money) ?: unknown
      if (i == BARS.lastIndex) "${text(R.string.mighty_glance_today_bar)} $amount" else amount
    }
    link(R.id.glance_week, usage, "${text(R.string.mighty_glance_week_cost)}. ${spoken.joinToString(", ")}")
    return true
  }

  private fun RemoteViews.taskRows(value: HomeSnapshot, maximum: Int, largeText: Boolean) {
    val recent = value.showTasks(now)
    val tasks = if (recent) value.tasks.take(maximum) else emptyList()
    val more = when {
      !recent || (tasks.isEmpty() && value.active != 0) -> text(R.string.mighty_glance_refresh)
      value.active == 0 -> text(R.string.mighty_glance_idle)
      value.active > tasks.size -> context.getString(R.string.mighty_glance_more, (value.active - tasks.size).toString())
      else -> ""
    }
    show(R.id.glance_tasks, true)
    setTextViewText(R.id.glance_more_count, more)
    show(R.id.glance_more, more.isNotEmpty())
    link(R.id.glance_more, all, "${text(R.string.mighty_glance_list)}. $more")
    val seen = mutableMapOf<String?, Int>()
    tasks.forEach { item ->
      val row = RemoteViews(context.packageName, R.layout.mighty_glance_task)
      val status = text(if (item.waiting) R.string.mighty_glance_waiting else R.string.mighty_glance_running)
      // MC-430: a hidden title reads "Chat 1", "Bot 1" or "Loop 1", numbered within its kind, instead of "Task 1".
      val number = (seen[item.kind] ?: 0) + 1
      seen[item.kind] = number
      val kind = when (item.kind) {
        "bot" -> R.string.mighty_glance_kind_bot
        "loop" -> R.string.mighty_glance_kind_loop
        "session" -> R.string.mighty_glance_kind_session
        else -> R.string.mighty_glance_task
      }
      val title = item.title ?: "${text(kind)} $number"
      row.setImageViewResource(R.id.glance_task_icon, if (item.waiting) R.drawable.mighty_glance_waiting else R.drawable.mighty_glance_running)
      row.setTextViewText(R.id.glance_title, title)
      row.setTextViewText(R.id.glance_host, item.host)
      row.show(R.id.glance_host, !largeText && item.host != null)
      row.setTextViewText(R.id.glance_status, status)
      row.setTextColor(R.id.glance_status, if (item.waiting) amber else blue)
      row.link(R.id.glance_task, "$all?task=${item.key}", listOfNotNull(title, item.host, status).joinToString(". "))
      addView(R.id.glance_rows, row)
    }
  }
}
