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
import java.util.Date
import kotlin.math.roundToInt

/** Medium and large use the same counts. The number of visible task rows never changes the total. */
internal class HomeWidgetViews(
  private val context: Context,
  private val snapshot: HomeSnapshot?,
  private val now: Long,
) {
  private val compact = CompactDecimalFormat.getInstance(
    context.resources.configuration.locales[0], CompactDecimalFormat.CompactStyle.SHORT,
  ).apply { maximumFractionDigits = 1 }
  private val time = DateFormat.getTimeFormat(context)
  private val date = DateFormat.getMediumDateFormat(context)
  private val all = "mightycode://glance"
  private val usage = "$all?view=usage"
  private val amber = context.getColor(R.color.mighty_glance_amber)
  private val blue = context.getColor(R.color.mighty_glance_blue)
  private val secondary = context.getColor(R.color.mighty_glance_secondary)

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

  private class Layout(width: Int, height: Int, scale: Float) {
    val expanded = scale > 1.05f
    val largeText = scale >= 1.35f
    val tight = height < 128 || expanded
    val compactColumns = width < WIDE || expanded
    val showUsage = height >= 220 || !expanded || (height >= 128 && !largeText)
    val showModels = height >= 316 || (height >= 288 && !largeText) || (height >= 110 && !expanded)
    val padding = when {
      height < 128 -> 1
      tight || height < 220 -> 3
      else -> 8
    }
    // MC-430: as many rows as the height left under the header, the counts, the usage block and the list title holds,
    // so a tall widget lists more work instead of centering three rows in empty space.
    val rows = when {
      height < 250 -> 0
      largeText -> if (height >= 300) 2 else 1
      // Enlarged text makes every row taller than ROW, so it keeps the fixed counts that fit at that size.
      expanded -> if (height >= 316) 3 else 2
      else -> ((height - 2 * padding - HEADER - SUMMARY - (if (showUsage) USAGE else 0) - LIST_TITLE) / ROW)
        .coerceIn(if (height >= 288) 3 else 2, HomeSnapshot.MAX_TASKS)
    }
  }

  companion object {
    const val WIDE = 290
    private const val HEADER = 22
    private const val SUMMARY = 50
    private const val USAGE = 46
    private const val LIST_TITLE = 31
    private const val ROW = 40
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
    show(R.id.glance_usage, available && layout.showUsage)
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
      val stale = if (last.isNotEmpty() && data.stale(now)) text(R.string.mighty_glance_stale) else ""
      // Prioritize the clock on a launcher's minimum width. TalkBack retains the full context.
      val stamp = "$last $stale".trim()
      val shortHeader = largeText && height < 110
      setTextViewText(R.id.glance_connected, if (largeText || stale.isNotEmpty()) count else range)
      size(R.id.glance_connected, if (shortHeader) 9 else 11)
      setTextColor(R.id.glance_connected, if (data.connected < data.totalHosts) amber else secondary)
      setTextViewText(R.id.glance_time, stamp)
      size(R.id.glance_time, if (shortHeader || (largeText && stale.isNotEmpty())) 9 else 11)
      setTextColor(R.id.glance_time, if (stale.isEmpty()) secondary else amber)
      val checked = if (last.isNotEmpty()) "${text(R.string.mighty_glance_checked)} ${date.format(Date(data.updatedAt))} $stamp" else ""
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
    summary(data, layout)
    if (layout.showUsage) usageRows(data, layout)
    if (layout.rows > 0) taskRows(data, layout.rows, layout.expanded)
  }

  private fun RemoteViews.summary(value: HomeSnapshot, layout: Layout) {
    val expanded = layout.expanded
    val largeText = layout.largeText
    val show = value.showTasks(now)
    val count = if (show) value.active.toString() else text(R.string.mighty_glance_unavailable)
    val running = "${text(R.string.mighty_glance_running)} ${value.active - value.needsAttention}"
    val waiting = "${text(R.string.mighty_glance_waiting)} ${value.needsAttention}"
    val label = text(if (expanded) R.string.mighty_glance_active_short else R.string.mighty_glance_active)
    setTextViewText(R.id.glance_active_label, label)
    setTextViewText(R.id.glance_count, count)
    setTextViewText(R.id.glance_running, running)
    setTextViewText(R.id.glance_waiting, if (expanded) value.needsAttention.toString() else waiting)
    setTextColor(R.id.glance_waiting, if (value.needsAttention > 0) amber else secondary)
    show(R.id.glance_alert, show && expanded && value.needsAttention > 0)
    show(R.id.glance_breakdown, show)
    show(R.id.glance_running, !layout.tight)
    show(R.id.glance_waiting, !expanded || value.needsAttention > 0)
    size(R.id.glance_active_label, if (largeText) 10 else 11)
    val numberSize = if (largeText) 14 else if (layout.tight) 15 else 22
    size(R.id.glance_count, if (!show) 13 else if (count.length > 3) minOf(16, numberSize) else numberSize)
    val description = text(R.string.mighty_glance_active) + " " + if (show) "$count. $running. $waiting" else count
    link(R.id.glance_activity, all, description)

    val hasTokens = value.showTokens(now)
    val today = text(R.string.mighty_glance_today)
    val models = "${text(R.string.mighty_glance_models)} ${value.modelCount}"
    val units = text(R.string.mighty_glance_tokens)
    val amount = if (hasTokens) compact.format(value.tokens) else
      text(if (value.tokens == null) R.string.mighty_glance_unavailable else R.string.mighty_glance_expired)
    val todayLabel = when {
      expanded -> text(R.string.mighty_glance_today_short)
      hasTokens && !layout.tight -> "${if (layout.compactColumns) text(R.string.mighty_glance_today_short) else today} · $models"
      else -> today
    }
    setTextViewText(R.id.glance_today_label, todayLabel)
    size(R.id.glance_today_label, if (largeText) 10 else 11)
    setTextViewText(R.id.glance_tokens, amount)
    size(R.id.glance_tokens, if (!hasTokens) 13 else if (amount.length > 6) minOf(16, numberSize) else numberSize)
    show(R.id.glance_unit, hasTokens && !layout.compactColumns)
    link(R.id.glance_today, usage, if (hasTokens) "$today. $models. ${value.tokens} $units" else "$today. $amount")
  }

  // Keep model tokens and account limits separate, especially when a provider has multiple login profiles.
  private fun RemoteViews.usageRows(value: HomeSnapshot, layout: Layout) {
    val spoken = mutableListOf<String>()
    val models = if (layout.showModels && value.showTokens(now)) value.models else emptyList()
    val quotas = value.visibleQuotas(now)
    show(R.id.glance_models, models.isNotEmpty())
    show(R.id.glance_quotas, quotas.isNotEmpty())
    show(R.id.glance_quota_status, quotas.isEmpty())
    for (model in models) {
      val metric = RemoteViews(context.packageName, R.layout.mighty_glance_metric)
      metric.setTextViewText(R.id.glance_label, model.label)
      metric.setTextViewText(R.id.glance_amount, compact.format(model.tokens))
      metric.show(R.id.glance_meter, false)
      addView(R.id.glance_models, metric)
      spoken += "${model.label} ${model.tokens} ${text(R.string.mighty_glance_tokens)}"
    }
    val used = text(R.string.mighty_glance_used)
    if (quotas.isEmpty()) {
      // MC-430: limits the computer does not share say where to turn them on, not just "not shared".
      val line = when (value.quotaState) {
        "private" -> text(R.string.mighty_glance_share_hint)
        "unavailable" -> "$used · ${text(R.string.mighty_glance_missing)}"
        else -> "$used · ${text(R.string.mighty_glance_expired)}"
      }
      setTextViewText(R.id.glance_quota_status, line)
      spoken += line
    }
    for (quota in quotas) {
      val period = when (quota.period) {
        "5h" -> text(R.string.mighty_glance_hours)
        "7d" -> text(R.string.mighty_glance_week)
        else -> quota.period
      }
      val metric = RemoteViews(context.packageName, R.layout.mighty_glance_metric)
      val percent = quota.usedPercent.roundToInt()
      val stale = now >= quota.staleAt
      val marker = text(if (stale) R.string.mighty_glance_stale else R.string.mighty_glance_usedshort)
      val short = layout.compactColumns && quotas.size > 1
      metric.setTextViewText(R.id.glance_label, "${quota.label} ${if (short) quota.period else period}")
      metric.size(R.id.glance_label, 11)
      metric.setTextViewText(R.id.glance_amount, if (short && !stale) "$percent%" else "$percent% $marker")
      metric.setTextColor(R.id.glance_amount, if (percent >= 80 || stale) amber else blue)
      metric.setProgressBar(R.id.glance_meter, 100, percent, false)
      addView(R.id.glance_quotas, metric)
      val measured = Date(quota.measuredAt)
      spoken += "${quota.label}. $period. $used $percent% $marker. ${text(R.string.mighty_glance_timestamp)} ${date.format(measured)} ${time.format(measured)}"
    }
    link(R.id.glance_usage, usage, spoken.joinToString(". "))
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
