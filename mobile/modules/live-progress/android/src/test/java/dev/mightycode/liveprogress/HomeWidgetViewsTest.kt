package dev.mightycode.liveprogress

import android.Manifest
import android.app.Application
import android.app.job.JobInfo
import android.app.job.JobScheduler
import android.app.NotificationChannel
import android.app.NotificationManager
import android.appwidget.AppWidgetManager
import android.content.ComponentName
import android.content.Context
import android.text.format.DateFormat
import android.util.SizeF
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.RemoteViews
import android.widget.TextView
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowAppWidgetManager
import org.robolectric.util.ReflectionHelpers
import org.robolectric.util.ReflectionHelpers.ClassParameter
import java.util.Calendar
import java.util.Date
import kotlin.math.roundToInt

/** MC-475. Inflate the same RemoteViews the launcher gets. Intents stay inside Robolectric's fake application. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], qualifiers = "en-mdpi")
class HomeWidgetViewsTest {
  private val app: Application get() = RuntimeEnvironment.getApplication()
  private val snapshot = requireNotNull(HomeSnapshot.decode(widgetFixture()))
  private val now = snapshot.updatedAt
  /** The three layouts of MC-475. The progress list (MC-570) and the 2-cell widget have their own tests below. */
  private val styles = HomeWidgetViews.STYLES - HomeWidgetViews.PROGRESS

  private fun data(edit: JSONObject.() -> Unit) = requireNotNull(HomeSnapshot.decode(JSONObject(widgetFixture()).apply(edit).toString()))

  /** Both limits of one account, 60% and 21% left. */
  private val busy = snapshot.copy(quotas = listOf(
    snapshot.quotas[0].copy(label = "Claude", usedPercent = 40.0, measuredAt = now),
    snapshot.quotas[1].copy(label = "Claude", usedPercent = 79.0, measuredAt = now),
  ))
  /** No task, limits not shared, one of two computers connected. */
  private val idle = data {
    put("active", 0); put("needsAttention", 0); put("tasks", JSONArray()); put("connected", 1)
    put("quotaState", "private"); put("quotas", JSONArray())
  }
  /** The five-hour limit almost used up (7% left, resets in 38 minutes), the weekly one at 21%. */
  private val low = busy.copy(quotas = listOf(
    busy.quotas[0].copy(usedPercent = 93.0, resetsAt = now + 38 * 60_000L - 5_000),
    busy.quotas[1],
  ))
  private val unavailable = data { put("quotaState", "unavailable"); put("quotas", JSONArray()) }
  private val offline = data {
    put("connected", 0); put("active", 0); put("needsAttention", 0); put("tasks", JSONArray()); put("models", JSONArray())
    put("quotas", JSONArray()); put("tokens", JSONObject.NULL); put("cost", JSONObject.NULL)
  }
  private val unpaired = offline.copy(totalHosts = 0)

  private fun render(
    style: String, height: Int, width: Int = 320, at: Long = now, data: HomeSnapshot? = busy, refreshing: Boolean = false,
  ): View {
    val scale = app.resources.configuration.fontScale
    val view = HomeWidgetViews(app, data, at, style, refreshing).render(height, scale, width).apply(app, FrameLayout(app))
    val density = app.resources.displayMetrics.density
    val w = (width * density).roundToInt()
    val h = (height * density).roundToInt()
    view.measure(
      View.MeasureSpec.makeMeasureSpec(w, View.MeasureSpec.EXACTLY),
      View.MeasureSpec.makeMeasureSpec(h, View.MeasureSpec.EXACTLY),
    )
    view.layout(0, 0, w, h)
    return view
  }

  private fun View.text(id: Int) = findViewById<TextView>(id).text.toString()
  /** Visible up to the widget's root (the view is not attached to a window, so [View.isShown] is always false). */
  private fun View.visible(): Boolean {
    var view: View? = this
    while (view != null) {
      if (view.visibility != View.VISIBLE) return false
      view = view.parent as? View
    }
    return true
  }
  private fun View.shown(id: Int) = findViewById<View>(id)?.visible() == true
  private fun View.rows() = findViewById<ViewGroup>(R.id.glance_rows)
  private fun View.cells(): List<View> {
    val ids = listOf(R.id.glance_limits, R.id.glance_rings, R.id.glance_rings_row)
    return ids.mapNotNull { findViewById<ViewGroup>(it) }.filter { it.visibility == View.VISIBLE }
      .flatMap { group -> (0 until group.childCount).map(group::getChildAt) }
      .filter { it.findViewById<View>(R.id.glance_percent) != null }
  }

  // A TextView can have a valid layout while its parent clips the lower half of its glyphs. Check the real line bounds and
  // every visible ancestor.
  private fun assertFitsVertically(view: View, case: String) {
    if (view.visibility != View.VISIBLE) return
    if (view is TextView && view.text.isNotEmpty()) {
      assertTrue("$case '${view.text}' ${view.height} < ${view.layout.getLineBottom(0)}", view.height >= view.layout.getLineBottom(0))
    }
    if (view is ViewGroup) for (i in 0 until view.childCount) {
      val child = view.getChildAt(i)
      if (child.visibility != View.VISIBLE) continue
      val name = runCatching { app.resources.getResourceEntryName(child.id) }.getOrDefault(child.id.toString())
      assertTrue("$case $name ${child.top}..${child.bottom} in ${view.height}", child.top >= 0 && child.bottom <= view.height)
      assertFitsVertically(child, case)
    }
  }

  @Test @GraphicsMode(GraphicsMode.Mode.NATIVE)
  fun everyLayoutFitsEveryStateSizeAndTextScale() {
    val states = listOf("busy" to busy, "idle" to idle, "low" to low, "unavailable" to unavailable, "offline" to offline, "unpaired" to unpaired)
    for (locale in listOf("en", "ko-rKR")) for (density in listOf("mdpi", "xxhdpi")) {
      RuntimeEnvironment.setQualifiers("$locale-$density")
      for (scale in listOf(1f, 1.1f, 1.15f, 1.2f, 1.3f, 2f)) {
        RuntimeEnvironment.setFontScale(scale)
        for (style in styles) for ((name, data) in states) for (height in listOf(100, 110, 128, 160, 200, 250, 288, 316, 440)) {
          for (width in listOf(230, 320)) {
            val case = "$style $name $locale $density ${scale}x ${width}x$height"
            // 25 minutes later: an old snapshot with an amber pill and muted limits.
            val view = render(style, height, width, at = if (name == "low") now + 25 * 60_000L else now, data = data)
            assertFitsVertically(view, case)
            if (name == "busy" || name == "low") {
              assertEquals(case, 2, view.cells().size)
              for (cell in view.cells()) {
                val percent = cell.findViewById<TextView>(R.id.glance_percent)
                assertTrue(case, percent.visible() && percent.width > 0)
                assertEquals("$case ${percent.text}", 0, percent.layout.getEllipsisCount(0))
              }
              // The task counts stay wherever 1x or slightly larger text leaves room for a line under the limits.
              if (scale < 1.35f && height >= 128) assertTrue(case, view.shown(R.id.glance_count_line))
            }
          }
        }
      }
    }
  }

  @Test fun eachLayoutShowsWhatIsLeftOfTheLimits() {
    RuntimeEnvironment.setQualifiers("en-mdpi")
    val blue = app.getColor(R.color.mighty_glance_blue)
    val amber = app.getColor(R.color.mighty_glance_amber_strong)
    val red = app.getColor(R.color.mighty_glance_red)
    for (style in styles) {
      val view = render(style, 288)
      val cells = view.cells()
      assertEquals(style, listOf("60%", "21%"), cells.map { it.text(R.id.glance_percent) })
      if (style != HomeWidgetViews.RINGS) {
        assertEquals(style, listOf("5h left", "Weekly left"), cells.map { it.text(R.id.glance_label) })
        assertEquals(listOf(blue, amber), cells.map { it.findViewById<TextView>(R.id.glance_percent).currentTextColor })
      } else {
        assertTrue(cells[0].text(R.id.glance_label).startsWith("5h · "))
        assertTrue(cells[0].shown(R.id.glance_ring))
        assertTrue(cells[1].shown(R.id.glance_ring_warn))
      }
      // Under 10% the limit turns red and counts down to its reset.
      val urgent = render(style, 288, data = low).cells()[0]
      assertEquals("7%", urgent.text(R.id.glance_percent))
      when (style) {
        HomeWidgetViews.LIMITS -> {
          assertEquals(red, urgent.findViewById<TextView>(R.id.glance_percent).currentTextColor)
          assertEquals("Resets in 38 min", urgent.text(R.id.glance_reset))
          assertEquals(red, urgent.findViewById<TextView>(R.id.glance_reset).currentTextColor)
        }
        HomeWidgetViews.RINGS -> {
          assertTrue(urgent.shown(R.id.glance_ring_low))
          assertEquals("5h · 38 min", urgent.text(R.id.glance_label))
        }
        else -> assertEquals(red, urgent.findViewById<TextView>(R.id.glance_percent).currentTextColor)
      }
    }
    // Two accounts keep their names.
    val labels = render(HomeWidgetViews.LIMITS, 288, data = snapshot).cells().map { it.text(R.id.glance_label) }
    assertEquals(listOf("Codex 5h left", "Claude Weekly left"), labels)
    assertEquals(listOf("28%", "14%"), render(HomeWidgetViews.LIMITS, 288, data = snapshot).cells().map { it.text(R.id.glance_percent) })
  }

  @Test fun aLowLimitRedrawsWhenItsCountdownChanges() {
    val at = low.quotas[0].resetsAt!!
    assertEquals(at - 37 * 60_000L, HomeWidgetViews.nextTick(low, now))
    // A limit with room, or an old measurement, does not count down.
    assertNull(HomeWidgetViews.nextTick(busy, now))
    assertNull(HomeWidgetViews.nextTick(low, now + 20 * 60_000L))
  }

  @Test fun theTaskListPutsWaitingTasksFirstWithAReplyButton() {
    RuntimeEnvironment.setQualifiers("en-mdpi")
    val json = JSONObject(widgetFixture())
    val tasks = json.getJSONArray("tasks")
    tasks.getJSONObject(0).put("waiting", false)
    tasks.getJSONObject(2).put("waiting", true)
    val data = requireNotNull(HomeSnapshot.decode(json.toString())).copy(quotas = busy.quotas)
    val view = render(HomeWidgetViews.TASKS, 316, data = data)
    val rows = view.rows()
    assertEquals(4, rows.childCount)
    // MC-430: hidden titles read "Chat 1", "Chat 2", numbered within their kind.
    assertEquals(listOf("Sync", "Chat 1", "Build", "Chat 2"), (0 until 4).map { rows.getChildAt(it).text(R.id.glance_title) })
    assertTrue(rows.getChildAt(0).shown(R.id.glance_answer))
    assertEquals("Waiting for your reply", rows.getChildAt(0).text(R.id.glance_sub))
    assertFalse(rows.getChildAt(1).shown(R.id.glance_answer))
    assertEquals("Mac · Bot", rows.getChildAt(2).text(R.id.glance_sub))
    assertEquals("Tasks 5", view.text(R.id.glance_count_line))
    assertEquals("· 1 need you", view.text(R.id.glance_need))
    assertEquals("+1 more", view.text(R.id.glance_more))
    // Layout H says "Reply ›" under the title instead of a button and lists three rows.
    val rings = render(HomeWidgetViews.RINGS, 288, data = data)
    assertEquals(3, rings.rows().childCount)
    assertEquals("Reply ›", rings.rows().getChildAt(0).text(R.id.glance_sub))
    assertFalse(rings.rows().getChildAt(0).shown(R.id.glance_answer))
    assertEquals("+2 more", rings.text(R.id.glance_more))
    // Layout G: two rows at its usual 4×3 size.
    assertEquals(2, render(HomeWidgetViews.LIMITS, 288, data = data).rows().childCount)
  }

  @Test @GraphicsMode(GraphicsMode.Mode.NATIVE)
  fun largeTextKeepsFewerRows() {
    for (style in styles) {
      RuntimeEnvironment.setFontScale(1f)
      val normal = render(style, 440).rows().childCount
      RuntimeEnvironment.setFontScale(2f)
      val large = render(style, 440).rows().childCount
      assertTrue("$style $normal $large", normal >= 3 && large in 1..2)
    }
  }

  @Test fun shortWidgetsDropRowsFirst() {
    for (style in styles) {
      assertEquals(style, 0, render(style, 100).rows().childCount)
      // Layout H lists its tasks beside the rings, so a row fits there from 110dp.
      assertEquals(style, if (style == HomeWidgetViews.RINGS) 1 else 0, render(style, 110).rows().childCount)
      assertTrue(style, render(style, 316).rows().childCount > render(style, 200).rows().childCount)
    }
  }

  @Test @Config(qualifiers = "ko-rKR-mdpi")
  fun idleAndUnsharedStatesSayWhatToDo() {
    for (style in styles) {
      val view = render(style, 288, data = idle)
      assertTrue(style, view.shown(R.id.glance_idle))
      assertEquals("진행 중인 작업이 없어요", view.text(R.id.glance_idle_title))
      assertEquals("컴퓨터 1대 대기 중", view.text(R.id.glance_idle_hosts))
      assertEquals("컴퓨터 1/2 연결", view.text(R.id.glance_idle_off))
      assertTrue(view.shown(R.id.glance_new))
      assertEquals("＋ 새 요청", view.text(R.id.glance_new))
      assertFalse(view.shown(R.id.glance_list_head))
      // The amber connection chip in the header.
      assertTrue(view.shown(R.id.glance_connected))
      assertEquals("1/2", view.text(R.id.glance_connected))
    }
    val limits = render(HomeWidgetViews.LIMITS, 288, data = idle)
    assertTrue(limits.shown(R.id.glance_limits_off))
    assertEquals("남은 한도가 꺼져 있어요", limits.text(R.id.glance_off_title))
    assertEquals("PC에서 한도 공유를 켜면 5시간·주간 한도가 여기 보여요", limits.text(R.id.glance_off_body))
    assertEquals("켜는 법", limits.text(R.id.glance_off_button))
    val rings = render(HomeWidgetViews.RINGS, 288, data = idle)
    assertEquals(listOf("꺼짐", "꺼짐"), rings.cells().map { it.text(R.id.glance_percent) })
    assertTrue(rings.cells().all { it.shown(R.id.glance_ring_off) })
    assertEquals("켜는 법 ›", rings.text(R.id.glance_off_button))
    val tasks = render(HomeWidgetViews.TASKS, 288, data = idle)
    assertEquals("한도 꺼짐", tasks.text(R.id.glance_off_title))
    assertEquals("PC에서 한도 공유를 켜세요", tasks.text(R.id.glance_off_body))
    assertEquals("켜는 법 ›", tasks.text(R.id.glance_off_button))
    // Limits the computer cannot read: a short muted note, no button.
    val note = render(HomeWidgetViews.LIMITS, 288, data = unavailable)
    assertTrue(note.shown(R.id.glance_limits_note))
    assertEquals("남은 한도 · 미제공", note.text(R.id.glance_limits_note))
    assertFalse(render(HomeWidgetViews.TASKS, 288, data = unavailable).shown(R.id.glance_off_button))
    assertFalse(render(HomeWidgetViews.RINGS, 288, data = unavailable).shown(R.id.glance_off_button))
    // No computer: the setup text, still a link to the app.
    for (style in styles) {
      val empty = render(style, 288, data = unpaired)
      assertTrue(empty.shown(R.id.glance_empty))
      assertFalse(empty.shown(R.id.glance_body))
      assertFalse(empty.shown(R.id.glance_refresh))
      assertEquals("연결된 컴퓨터가 없어요", render(style, 288, data = offline).text(R.id.glance_empty))
    }
  }

  private fun clickOpens(view: View, id: Int, expected: String, case: String) {
    val target = view.findViewById<View>(id)
    assertNotNull("$case ${app.resources.getResourceEntryName(id)}", target)
    assertTrue("$case ${app.resources.getResourceEntryName(id)}", target.performClick())
    val intent = shadowOf(app).nextStartedActivity
    assertEquals(case, app.packageName, intent.`package`)
    assertEquals("$case ${app.resources.getResourceEntryName(id)}", expected, intent.dataString)
  }

  @Test fun everyAreaOpensItsOwnPlace() {
    val glance = "mightycode://glance"
    for (style in styles) {
      val view = render(style, 316)
      clickOpens(view, android.R.id.background, glance, style)
      clickOpens(view, R.id.glance_header, glance, style)
      clickOpens(view, R.id.glance_list_head, glance, style)
      clickOpens(view, R.id.glance_limit_area, "$glance?view=limits", style)
      val waiting = view.rows().getChildAt(0)
      clickOpens(waiting, R.id.glance_task, "$glance?task=AB_123456789", style)
      clickOpens(waiting, if (style == HomeWidgetViews.RINGS) R.id.glance_sub else R.id.glance_answer, "$glance?task=AB_123456789&answer=1", style)
      clickOpens(view.rows().getChildAt(1), R.id.glance_task, "$glance?task=X0DEcf2323-c", style)

      val off = render(style, 316, data = idle)
      clickOpens(off, R.id.glance_off_button, "$glance?view=limits-help", style)
      clickOpens(off, R.id.glance_limit_area, "$glance?view=limits-help", style)
      clickOpens(off, R.id.glance_new, "$glance?view=new", style)
      clickOpens(off, R.id.glance_idle, glance, style)
      if (style != HomeWidgetViews.RINGS) clickOpens(off, R.id.glance_limits_off, "$glance?view=limits-help", style)

      clickOpens(render(style, 316, data = unpaired), R.id.glance_empty, glance, style)
      clickOpens(render(style, 316, data = unavailable), R.id.glance_limit_area, "$glance?view=limits", style)
    }
  }

  @Test fun theRefreshPillSendsTheWidgetItsOwnBroadcast() {
    for (style in styles) {
      val view = render(style, 316)
      val pill = view.findViewById<View>(R.id.glance_refresh)
      assertTrue(pill.visible())
      assertEquals(DateFormat.getTimeFormat(app).format(Date(now)), view.text(R.id.glance_refresh_text))
      assertTrue(pill.performClick())
      val intent = shadowOf(app).broadcastIntents.last()
      assertEquals(MightyHomeWidget.REFRESH, intent.action)
      assertEquals(ComponentName(app, MightyHomeWidget::class.java), intent.component)
      assertTrue(pill.contentDescription.startsWith("Refresh."))
      // While a refresh runs the pill says so.
      assertEquals("Updating…", render(style, 316, refreshing = true).text(R.id.glance_refresh_text))
    }
  }

  // MC-432: the app refreshes the widget only while it is open or from the pill. Old values stay with their age.
  @Test @Config(qualifiers = "ko-rKR-mdpi")
  fun anOldSnapshotKeepsItsValuesWithTheirAge() {
    val base = Calendar.getInstance().apply {
      timeInMillis = now
      set(Calendar.HOUR_OF_DAY, 10)
      set(Calendar.MINUTE, 0)
      set(Calendar.SECOND, 0)
      set(Calendar.MILLISECOND, 0)
    }.timeInMillis
    val data = busy.copy(
      updatedAt = base,
      todayUntil = null,
      quotas = listOf(
        busy.quotas[0].copy(measuredAt = base - 300_000, resetsAt = base + 1_800_000),
        busy.quotas[1].copy(measuredAt = base, resetsAt = base + 3 * 86_400_000L),
      ),
    )
    val amber = app.getColor(R.color.mighty_glance_amber)
    val secondary = app.getColor(R.color.mighty_glance_secondary)
    for (style in styles) {
      // 25 minutes later: an amber pill with the age; the limits stay, muted with their age.
      val soon = render(style, 316, at = base + 25 * 60_000L, data = data)
      assertEquals("25분 전", soon.text(R.id.glance_refresh_text))
      assertEquals(amber, soon.findViewById<TextView>(R.id.glance_refresh_text).currentTextColor)
      assertEquals(listOf("60%", "21%"), soon.cells().map { it.text(R.id.glance_percent) })
      assertEquals(secondary, soon.cells()[1].findViewById<TextView>(R.id.glance_percent).currentTextColor)
      if (style == HomeWidgetViews.LIMITS) assertEquals("25분 전 기준", soon.cells()[1].text(R.id.glance_reset))
      if (style == HomeWidgetViews.RINGS) assertTrue(soon.cells()[1].shown(R.id.glance_ring_old))
      assertTrue(soon.rows().childCount > 0)

      // 90 minutes later: the first limit was reset, the list gives way to a line that refreshes the widget.
      val later = render(style, 316, at = base + 90 * 60_000L, data = data)
      assertEquals("1시간 전", later.text(R.id.glance_refresh_text))
      assertEquals("—", later.cells()[0].text(R.id.glance_percent))
      if (style == HomeWidgetViews.LIMITS) assertEquals("초기화됨", later.cells()[0].text(R.id.glance_reset))
      assertEquals(0, later.rows().childCount)
      assertTrue(later.shown(R.id.glance_stale_line))
      assertEquals(app.getString(R.string.mighty_glance_refresh), later.text(R.id.glance_stale_line))
      assertTrue(later.findViewById<View>(R.id.glance_stale_line).performClick())
      assertEquals(MightyHomeWidget.REFRESH, shadowOf(app).broadcastIntents.last().action)
      // The counts stay, muted, and say how old they are.
      assertEquals("작업 5", later.text(R.id.glance_count_line))
      assertTrue(later.findViewById<View>(R.id.glance_list_head).contentDescription.contains("기준"))

      // The next day the pill says "Yesterday".
      assertEquals("어제", render(style, 316, at = base + 86_400_000L, data = data).text(R.id.glance_refresh_text))
    }
  }

  // Native glyph measurements catch truncation that Robolectric's legacy text metrics miss.
  @Test @GraphicsMode(GraphicsMode.Mode.NATIVE)
  fun narrowHeadersShowTheWholePillAndChip() {
    val clipped = mutableListOf<String>()
    // A two-digit hour in both 12- and 24-hour clocks, independent of the build machine's zone.
    val checked = Calendar.getInstance().apply {
      timeInMillis = now
      set(Calendar.HOUR_OF_DAY, 23)
    }.timeInMillis
    val data = busy.copy(updatedAt = checked, connected = 1)
    for (locale in listOf("en", "ko-rKR", "ja-rJP", "zh-rCN")) {
      RuntimeEnvironment.setQualifiers("$locale-mdpi")
      for (scale in listOf(1f, 1.3f, 1.5f, 2f)) {
        RuntimeEnvironment.setFontScale(scale)
        for (style in styles) for (minutes in listOf(0, 16, 180)) for (refreshing in listOf(false, true)) {
          val view = render(style, 128, 230, at = checked + minutes * 60_000L, data = data, refreshing = refreshing)
          val header = view.findViewById<View>(R.id.glance_header)
          val clock = DateFormat.getTimeFormat(app).format(Date(checked))
          val expected = when {
            refreshing -> app.getString(R.string.mighty_glance_refreshing)
            minutes == 0 -> clock
            minutes == 16 -> app.getString(R.string.mighty_glance_minutes_ago, "15")
            else -> app.getString(R.string.mighty_glance_yesterday)
          }
          assertEquals(expected, view.text(R.id.glance_refresh_text))
          assertEquals("1/2", view.text(R.id.glance_connected))
          assertTrue(header.contentDescription.contains(clock))
          for (id in listOf(R.id.glance_refresh_text, R.id.glance_connected)) {
            val text = view.findViewById<TextView>(id)
            if (text.width == 0 || text.layout.getEllipsisCount(0) != 0 || text.right > header.width) {
              clipped += "$locale ${scale}x $style ${minutes}m '${text.text}' (${text.width}px)"
            }
          }
        }
      }
    }
    assertTrue(clipped.joinToString("\n"), clipped.isEmpty())
  }

  // MC-567: a push that names no tasks leaves their number. The widget is up to date, so it must not ask for a refresh.
  @Test @Config(qualifiers = "ko-rKR-mdpi")
  fun tasksKnownOnlyByTheirNumberDoNotAskForARefresh() {
    val counted = data { put("tasks", JSONArray()) }
    for (style in styles) {
      val view = render(style, 316, data = counted)
      assertTrue(style, view.shown(R.id.glance_stale_line))
      assertEquals("작업 5개 진행 중 · 앱에서 보기", view.text(R.id.glance_stale_line))
      clickOpens(view, R.id.glance_stale_line, "mightycode://glance", style)
      val old = render(style, 316, at = now + 61 * 60_000L, data = counted)
      assertEquals(app.getString(R.string.mighty_glance_refresh), old.text(R.id.glance_stale_line))
    }
  }

  @Test fun aPlacedWidgetRefreshesItselfNowAndThen() {
    val jobs = app.getSystemService(JobScheduler::class.java)
    val current = JSONObject(widgetFixture()).put("updatedAt", now).toString()
    // Without a widget nothing is scheduled and nothing runs.
    assertTrue(MightyHomeWidget.setSnapshot(app, current))
    assertNull(jobs.getPendingJob(HomeWidgetRefreshJob.ID))
    assertFalse(MightyHomeWidget.wantsRefresh(app, now + 86_400_000L))

    shadowOf(AppWidgetManager.getInstance(app)).createWidgets(MightyHomeWidget::class.java, R.layout.mighty_glance, 1)
    assertTrue(MightyHomeWidget.setSnapshot(app, current))
    val job = requireNotNull(jobs.getPendingJob(HomeWidgetRefreshJob.ID))
    assertTrue(job.isPeriodic)
    assertEquals(30 * 60_000L, job.intervalMillis)
    assertTrue(job.isRequireBatteryNotLow)
    assertEquals(JobInfo.NETWORK_TYPE_ANY, job.networkType)
    // A push or the open app drew it a moment ago: the job has nothing to do. Later, or after the clock moved back, it does.
    assertFalse(MightyHomeWidget.wantsRefresh(app, now + 9 * 60_000L))
    assertTrue(MightyHomeWidget.wantsRefresh(app, now + 10 * 60_000L))
    assertTrue(MightyHomeWidget.wantsRefresh(app, now - 3_600_000L))

    MightyHomeWidget().onDisabled(app)
    assertNull(jobs.getPendingJob(HomeWidgetRefreshJob.ID))
  }

  @Test fun launcherReapplicationDropsStaleAndRevokedInformation() {
    val view = render(HomeWidgetViews.LIMITS, 316)
    assertTrue(view.rows().childCount > 0)
    HomeWidgetViews(app, busy, now + 3_600_000, HomeWidgetViews.LIMITS).render(316, 1f, 320).reapply(app, view)
    assertEquals(0, view.rows().childCount)
    // MC-432: an hour later the limits stay; only the task list gives way.
    assertEquals(2, view.findViewById<ViewGroup>(R.id.glance_limits).childCount)
    HomeWidgetViews(app, idle, now, HomeWidgetViews.LIMITS).render(316, 1f, 320).reapply(app, view)
    assertEquals(0, view.findViewById<ViewGroup>(R.id.glance_limits).childCount)
    HomeWidgetViews(app, null, now, HomeWidgetViews.LIMITS).render(316, 1f, 320).reapply(app, view)
    assertEquals(View.GONE, view.findViewById<View>(R.id.glance_body).visibility)
    assertEquals(View.GONE, view.findViewById<View>(R.id.glance_connected).visibility)
    assertEquals(0, view.rows().childCount)
    assertEquals(View.VISIBLE, view.findViewById<View>(R.id.glance_empty).visibility)
  }

  // ---- MC-570: the progress list ----

  private val listed = busy.copy(active = 3, tasks = busy.tasks.take(3))
  private fun View.row(index: Int) = rows().getChildAt(index)

  @Test @Config(qualifiers = "ko-rKR-mdpi")
  fun everyTaskShowsHowFarItsPlanHasCome() {
    val view = render(HomeWidgetViews.PROGRESS, 316, data = listed)
    assertEquals(3, view.rows().childCount)
    val waiting = view.row(0)
    assertEquals("대화 · 답을 기다려요", waiting.text(R.id.glance_sub))
    assertTrue(waiting.shown(R.id.glance_answer))
    assertFalse(waiting.shown(R.id.glance_count))
    // Step 3 of 7: two steps full and half of the third.
    val bar = waiting.findViewById<ImageView>(R.id.glance_bar)
    assertEquals(3571, bar.drawable.level)
    assertTrue(waiting.shown(R.id.glance_bar_gaps))
    // A task without a plan has no bar and says it runs.
    assertFalse(view.row(1).shown(R.id.glance_bar_box))
    assertEquals("실행 중", view.row(1).text(R.id.glance_count))
    assertEquals("Mac", view.row(1).text(R.id.glance_sub))
    assertEquals("4/6", view.row(2).text(R.id.glance_count))
    assertTrue(view.row(2).findViewById<View>(R.id.glance_task).contentDescription.endsWith("4/6"))
    assertEquals("5시간 60% 남음 · 주간 21% 남음", view.text(R.id.glance_limits_note))
    assertFalse(view.shown(R.id.glance_more))
    // Every step count up to ten is cut into its steps; a longer plan is one bar.
    for (total in 1..12) {
      val one = listed.copy(tasks = listOf(listed.tasks[2].copy(steps = HomeSnapshot.Steps(1, total))))
      assertEquals("$total", total in 2..10, render(HomeWidgetViews.PROGRESS, 316, data = one).row(0).shown(R.id.glance_bar_gaps))
    }
  }

  @Test @Config(qualifiers = "ko-rKR-mdpi")
  fun aShortProgressListKeepsItsTasksAndGivesUpTheRest() {
    val short = render(HomeWidgetViews.PROGRESS, 128, data = listed)
    assertEquals(2, short.rows().childCount)
    assertFalse(short.shown(R.id.glance_limit_area))
    assertFalse(short.row(0).shown(R.id.glance_sub))
    // A task that is not on the list is counted in the header.
    assertEquals("작업 3", short.text(R.id.glance_brand))
    val tall = render(HomeWidgetViews.PROGRESS, 440, data = busy)
    assertEquals(5, tall.rows().childCount)
    assertEquals("Mighty Code", tall.text(R.id.glance_brand))
    val some = render(HomeWidgetViews.PROGRESS, 250, data = busy)
    assertTrue(some.rows().childCount in 3..4)
    assertEquals("+${5 - some.rows().childCount}개 더", some.text(R.id.glance_more))
  }

  @Test @Config(qualifiers = "ko-rKR-mdpi")
  fun theProgressListSaysWhatToDoWithoutTasksOrLimits() {
    val view = render(HomeWidgetViews.PROGRESS, 288, data = idle)
    assertEquals("진행 중인 작업이 없어요", view.text(R.id.glance_idle_title))
    assertTrue(view.shown(R.id.glance_new))
    assertEquals("남은 한도가 꺼져 있어요", view.text(R.id.glance_limits_note))
    assertEquals("켜는 법 ›", view.text(R.id.glance_off_button))
    assertEquals("남은 한도 · 미제공", render(HomeWidgetViews.PROGRESS, 288, data = unavailable).text(R.id.glance_limits_note))
    assertEquals("연결된 컴퓨터가 없어요", render(HomeWidgetViews.PROGRESS, 288, data = offline).text(R.id.glance_empty))
    val old = render(HomeWidgetViews.PROGRESS, 288, at = now + 61 * 60_000L)
    assertEquals(app.getString(R.string.mighty_glance_refresh), old.text(R.id.glance_stale_line))
    assertEquals(0, old.rows().childCount)
    val counted = render(HomeWidgetViews.PROGRESS, 288, data = data { put("tasks", JSONArray()) })
    assertEquals("작업 5개 진행 중 · 앱에서 보기", counted.text(R.id.glance_stale_line))
  }

  @Test @Config(qualifiers = "ko-rKR-mdpi")
  fun twoCellsShowTheTasksInEveryLayout() {
    for (style in HomeWidgetViews.STYLES) {
      val view = render(style, 180, 160, data = listed)
      assertEquals(style, 3, view.rows().childCount)
      assertEquals("!", view.row(0).text(R.id.glance_count))
      assertFalse(view.row(0).shown(R.id.glance_answer))
      assertEquals("4/6", view.row(2).text(R.id.glance_count))
      clickOpens(view.row(0), R.id.glance_task, "mightycode://glance?task=AB_123456789&answer=1", style)
      clickOpens(view.row(1), R.id.glance_task, "mightycode://glance?task=X0DEcf2323-c", style)
    }
    val two = listed.copy(active = 2, tasks = listed.tasks.drop(1))
    assertEquals("5시간 60% 남음", render(HomeWidgetViews.PROGRESS, 180, 160, data = two).text(R.id.glance_foot))
    // More tasks than rows, and an old snapshot, which a tap refreshes.
    assertEquals("+${5 - render(HomeWidgetViews.PROGRESS, 180, 160).rows().childCount}개 더", render(HomeWidgetViews.PROGRESS, 180, 160).text(R.id.glance_foot))
    val old = render(HomeWidgetViews.PROGRESS, 180, 160, at = now + 25 * 60_000L, data = two)
    assertEquals("↻ 25분 전", old.text(R.id.glance_foot))
    assertTrue(old.findViewById<View>(R.id.glance_foot).performClick())
    assertEquals(MightyHomeWidget.REFRESH, shadowOf(app).broadcastIntents.last().action)
    val none = render(HomeWidgetViews.PROGRESS, 180, 160, data = idle)
    assertEquals("진행 중인 작업이 없어요", none.text(R.id.glance_idle_title))
    clickOpens(none, R.id.glance_new, "mightycode://glance?view=new", "idle")
    assertEquals("연결된 컴퓨터가 없어요", render(HomeWidgetViews.PROGRESS, 180, 160, data = offline).text(R.id.glance_empty))
  }

  @Test @GraphicsMode(GraphicsMode.Mode.NATIVE)
  fun theNewRequestButtonIsOneWholeLineInTwoCells() {
    for (locale in listOf("en", "ko-rKR", "ja-rJP", "zh-rCN")) for (scale in listOf(1f, 1.3f, 2f)) {
      RuntimeEnvironment.setQualifiers("$locale-xxhdpi")
      RuntimeEnvironment.setFontScale(scale)
      for ((width, height) in listOf(110 to 110, 160 to 180)) {
        val button = render(HomeWidgetViews.PROGRESS, height, width, data = idle).findViewById<TextView>(R.id.glance_new)
        val case = "$locale ${scale}x ${width}x$height '${button.text}'"
        if (button.visibility != View.VISIBLE) continue
        assertEquals(case, 1, button.lineCount)
        assertTrue(case, button.layout.getLineWidth(0) <= button.width - button.paddingLeft - button.paddingRight)
        assertEquals(case, button.text.length, button.layout.getLineEnd(0))
      }
    }
  }

  @Test fun everyAreaOfTheProgressListOpensItsOwnPlace() {
    val glance = "mightycode://glance"
    val view = render(HomeWidgetViews.PROGRESS, 316)
    clickOpens(view, android.R.id.background, glance, "list")
    clickOpens(view, R.id.glance_limit_area, "$glance?view=limits", "list")
    clickOpens(view.row(0), R.id.glance_task, "$glance?task=AB_123456789", "list")
    clickOpens(view.row(0), R.id.glance_answer, "$glance?task=AB_123456789&answer=1", "list")
    val off = render(HomeWidgetViews.PROGRESS, 316, data = idle)
    clickOpens(off, R.id.glance_limit_area, "$glance?view=limits-help", "idle")
    clickOpens(off, R.id.glance_off_button, "$glance?view=limits-help", "idle")
    clickOpens(off, R.id.glance_new, "$glance?view=new", "idle")
  }

  @Test @GraphicsMode(GraphicsMode.Mode.NATIVE)
  fun theProgressListAndTwoCellsFitEverySizeAndTextScale() {
    val states = listOf("busy" to busy, "listed" to listed, "idle" to idle, "low" to low, "unavailable" to unavailable, "offline" to offline)
    for (locale in listOf("en", "ko-rKR")) for (density in listOf("mdpi", "xxhdpi")) {
      RuntimeEnvironment.setQualifiers("$locale-$density")
      for (scale in listOf(1f, 1.15f, 1.3f, 2f)) {
        RuntimeEnvironment.setFontScale(scale)
        for ((name, data) in states) for ((width, height) in HomeWidgetViews.SIZES + (320 to 440) + (160 to 220)) for (old in if (name == "busy" || name == "low") listOf(false, true) else listOf(false)) {
          val case = "$name $locale $density ${scale}x ${width}x$height old=$old"
          val view = render(HomeWidgetViews.PROGRESS, height, width, at = if (old) now + 25 * 60_000L else now, data = data)
          assertFitsVertically(view, case)
          if (name == "listed" && scale < 1.35f) assertTrue(case, view.rows().childCount >= if (height < 128 || scale > 1.2f && height < 160) 1 else 2)
        }
      }
    }
  }

  // The launcher takes 16 sizes at most, and one that fits every place the widget may be resized to.
  @Test fun theLauncherGetsNoMoreSizesThanAndroidTakes() {
    assertTrue(HomeWidgetViews.SIZES.size <= 16)
    assertEquals(HomeWidgetViews.SIZES.size, HomeWidgetViews.SIZES.distinct().size)
    assertTrue(HomeWidgetViews.SIZES.contains(110 to 100))
  }

  /** The widget as a launcher draws it at 320x316 dp. Without a size Android picks the smallest one, the 2-cell widget. */
  private fun ShadowAppWidgetManager.wide(id: Int): View {
    val info = (ReflectionHelpers.getField<Map<Int, Any>>(this, "widgetInfos")).getValue(id)
    val views = ReflectionHelpers.getField<RemoteViews>(info, "lastRemoteViews")
    val sized = ReflectionHelpers.callInstanceMethod<RemoteViews>(
      views, "getRemoteViewsToApply", ClassParameter.from(Context::class.java, app), ClassParameter.from(SizeF::class.java, SizeF(320f, 316f)),
    )
    return sized.apply(app, FrameLayout(app))
  }

  @Test fun theLayoutIsTheProgressListUntilTheUserPicksAnother() {
    val widgets = shadowOf(AppWidgetManager.getInstance(app))
    val id = widgets.createWidgets(MightyHomeWidget::class.java, R.layout.mighty_glance, 1).single()
    assertEquals("progress", MightyHomeWidget.layout(app))
    val current = JSONObject(widgetFixture()).put("updatedAt", System.currentTimeMillis()).toString()
    assertTrue(MightyHomeWidget.setSnapshot(app, current))
    assertNull(widgets.wide(id).findViewById<View>(R.id.glance_limits))
    assertEquals("4/6", widgets.wide(id).rows().getChildAt(2).text(R.id.glance_count))
    assertFalse(MightyHomeWidget.setLayout(app, "grid"))
    assertEquals("progress", MightyHomeWidget.layout(app))
    assertTrue(MightyHomeWidget.setLayout(app, "rings"))
    assertEquals("rings", MightyHomeWidget.layout(app))
    assertNotNull(widgets.wide(id).findViewById<View>(R.id.glance_rings))
    assertTrue(MightyHomeWidget.setLayout(app, "tasks"))
    val tasks = widgets.wide(id)
    assertNull(tasks.findViewById<View>(R.id.glance_rings))
    assertEquals("Tasks 5", tasks.findViewById<TextView>(R.id.glance_count_line).text.toString())
    // A value from somewhere else falls back to the default.
    app.getSharedPreferences("mighty-glance", 0).edit().putString("layout", "bogus").commit()
    assertEquals("progress", MightyHomeWidget.layout(app))
  }

  @Test fun theRefreshButtonSaysUpdatingUntilTheSnapshotOrTheTaskEnds() {
    val widgets = shadowOf(AppWidgetManager.getInstance(app))
    val id = widgets.createWidgets(MightyHomeWidget::class.java, R.layout.mighty_glance, 1).single()
    val updated = System.currentTimeMillis()
    val current = JSONObject(widgetFixture()).put("updatedAt", updated).toString()
    assertTrue(MightyHomeWidget.setSnapshot(app, current))
    fun pill() = widgets.wide(id).findViewById<TextView>(R.id.glance_refresh_text).text.toString()
    val clock = DateFormat.getTimeFormat(app).format(Date(updated))
    assertEquals(clock, pill())

    MightyHomeWidget.refresh(app)
    assertEquals("Updating…", pill())
    val service = shadowOf(app).nextStartedService
    assertEquals(ComponentName(app, HomeWidgetRefreshService::class.java), service.component)
    val prefs = app.getSharedPreferences("mighty-glance", 0)
    val until = prefs.getLong("refreshingUntil", 0)
    assertTrue(until > updated)
    // A second tap while it runs starts nothing.
    MightyHomeWidget.refresh(app)
    assertNull(shadowOf(app).nextStartedService)
    assertEquals(until, prefs.getLong("refreshingUntil", 0))

    // A new snapshot ends it.
    assertTrue(MightyHomeWidget.setSnapshot(app, current))
    assertEquals(clock, pill())
    assertFalse(prefs.contains("refreshingUntil"))

    // So does the task when nothing changed.
    MightyHomeWidget.refresh(app)
    assertEquals("Updating…", pill())
    MightyHomeWidget.endRefresh(app)
    assertEquals(clock, pill())

    // An old flag no longer counts.
    prefs.edit().putLong("refreshingUntil", updated - 1).commit()
    MightyHomeWidget.setLayout(app, "limits")
    assertEquals(clock, pill())
  }

  @Test fun anAppWidgetRemainsUsableWhenLiveNotificationPermissionIsRevoked() {
    val permission = Manifest.permission.POST_NOTIFICATIONS
    val manager = app.getSystemService(NotificationManager::class.java)
    val card = LiveCard(mapOf("id" to "running", "title" to "Test", "channelId" to "test"))
    manager.createNotificationChannel(NotificationChannel(card.channelId, "Test", NotificationManager.IMPORTANCE_LOW))
    shadowOf(app).grantPermissions(permission)
    assertTrue(LiveCardNotifier.post(app, card))
    assertEquals(1, manager.activeNotifications.size)
    shadowOf(app).denyPermissions(permission)
    assertTrue(LiveCardNotifier.cancel(app, card.id, card.tag))
    assertFalse(LiveCardNotifier.post(app, card))
    assertEquals(0, manager.activeNotifications.size)

    val widgets = shadowOf(AppWidgetManager.getInstance(app))
    val id = widgets.createWidgets(MightyHomeWidget::class.java, R.layout.mighty_glance, 1).single()
    val current = JSONObject(widgetFixture()).put("updatedAt", System.currentTimeMillis()).toString()
    assertTrue(MightyHomeWidget.setLayout(app, "tasks"))
    assertTrue(MightyHomeWidget.setSnapshot(app, current))
    assertEquals("Tasks 5", widgets.wide(id).findViewById<TextView>(R.id.glance_count_line).text.toString())
    assertEquals(0, manager.activeNotifications.size)
    shadowOf(app).grantPermissions(permission)
    assertTrue(LiveCardNotifier.post(app, card))
    assertEquals(1, manager.activeNotifications.size)
    assertTrue(MightyHomeWidget.setSnapshot(app, null))
    assertEquals(1, manager.activeNotifications.size)
  }

  @Test fun theProviderUpdatesEveryWidgetAndClearsItsPrivateCache() {
    val manager = shadowOf(AppWidgetManager.getInstance(app))
    val ids = manager.createWidgets(MightyHomeWidget::class.java, R.layout.mighty_glance, 2)
    assertTrue(MightyHomeWidget.setLayout(app, "tasks"))
    val current = JSONObject(widgetFixture()).put("updatedAt", System.currentTimeMillis()).toString()
    assertTrue(MightyHomeWidget.setSnapshot(app, current))
    for (id in ids) {
      assertEquals("Tasks 5", manager.wide(id).findViewById<TextView>(R.id.glance_count_line).text.toString())
    }
    val cache = app.noBackupFilesDir.resolve("mighty-glance-v1.json")
    assertFalse(cache.readText().contains("not-for-the-widget"))
    assertFalse(MightyHomeWidget.setSnapshot(app, "{"))
    assertFalse(cache.exists())
    assertTrue(MightyHomeWidget.setSnapshot(app, current))
    assertTrue(MightyHomeWidget.setSnapshot(app, null))
    assertFalse(cache.exists())
    for (id in ids) {
      assertEquals(View.GONE, manager.wide(id).findViewById<View>(R.id.glance_body).visibility)
    }
  }
}
