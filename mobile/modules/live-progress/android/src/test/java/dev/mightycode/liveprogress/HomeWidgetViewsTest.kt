package dev.mightycode.liveprogress

import android.Manifest
import android.app.Application
import android.app.NotificationChannel
import android.app.NotificationManager
import android.appwidget.AppWidgetManager
import android.text.format.DateFormat
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.TextView
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.util.Calendar
import java.util.Date
import kotlin.math.roundToInt

/** Inflate the same RemoteViews the launcher gets. Intents stay inside Robolectric's fake application. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], qualifiers = "en-mdpi")
class HomeWidgetViewsTest {
  private val app: Application get() = RuntimeEnvironment.getApplication()
  private val snapshot = requireNotNull(HomeSnapshot.decode(widgetFixture()))
  private val now = snapshot.updatedAt

  private fun render(height: Int, width: Int = 320, at: Long = now, data: HomeSnapshot = snapshot): View {
    val scale = app.resources.configuration.fontScale
    val view = HomeWidgetViews(app, data, at).render(height, scale, width).apply(app, FrameLayout(app))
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

  // MC-431 (option C): cost first, both limits as rings on a wide widget, the task list from 250dp.
  @Test fun everySizeShowsTheCostLimitsAndCountsAndTallerOnesAddRows() {
    for ((height, models, rows) in listOf(Triple(110, 1, 0), Triple(128, 2, 0), Triple(250, 2, 2), Triple(288, 2, 3), Triple(316, 2, 2))) {
      val view = render(height)
      assertEquals("5", view.findViewById<TextView>(R.id.glance_count).text.toString())
      assertEquals("$25.68", view.findViewById<TextView>(R.id.glance_tokens).text.toString())
      assertEquals(models, view.findViewById<ViewGroup>(R.id.glance_models).childCount)
      val quotas = view.findViewById<ViewGroup>(R.id.glance_quotas)
      assertEquals(2, quotas.childCount)
      assertEquals(listOf("72%", "86%"), (0..1).map { quotas.getChildAt(it).findViewById<TextView>(R.id.glance_percent).text.toString() })
      assertEquals(rows, view.findViewById<ViewGroup>(R.id.glance_rows).childCount)
      val last = view.findViewById<View>(if (rows > 0) R.id.glance_tasks else R.id.glance_summary)
      assertTrue("content exceeds ${height}dp: ${last.bottom}", last.bottom <= height)
    }
    val models = render(128).findViewById<ViewGroup>(R.id.glance_models)
    assertEquals(listOf("Sonnet" to "$23.50", "GPT-6.3" to "$1.32"), (0..1).map {
      val row = models.getChildAt(it)
      row.findViewById<TextView>(R.id.glance_label).text.toString() to row.findViewById<TextView>(R.id.glance_amount).text.toString()
    })
  }

  @Test fun theTallestWidgetAddsTheLimitAlertAndTheLastSevenDays() {
    val view = render(316)
    val alert = view.findViewById<TextView>(R.id.glance_limit_alert)
    assertEquals(View.VISIBLE, alert.visibility)
    assertTrue(alert.text.toString(), alert.text.startsWith("Claude Weekly 86% used"))
    val week = view.findViewById<View>(R.id.glance_week)
    assertEquals(View.VISIBLE, week.visibility)
    assertTrue(week.contentDescription.toString(), week.contentDescription.endsWith("today $25.68"))
    assertEquals(View.GONE, render(288).findViewById<View>(R.id.glance_week).visibility)
    // The 72% Codex ring stays blue; the 86% Claude ring turns amber.
    val quotas = view.findViewById<ViewGroup>(R.id.glance_quotas)
    assertEquals(View.VISIBLE, quotas.getChildAt(0).findViewById<View>(R.id.glance_ring).visibility)
    assertEquals(View.VISIBLE, quotas.getChildAt(1).findViewById<View>(R.id.glance_ring_warn).visibility)
    assertEquals(View.GONE, quotas.getChildAt(1).findViewById<View>(R.id.glance_ring).visibility)
  }

  @Test fun aComputerWithoutCostsShowsTokensInstead() {
    val json = JSONObject(widgetFixture()).apply { remove("cost"); remove("week") }.toString()
    val data = requireNotNull(HomeSnapshot.decode(json))
    val view = render(316, data = data)
    assertEquals("128K", view.findViewById<TextView>(R.id.glance_tokens).text.toString())
    assertEquals(app.getString(R.string.mighty_glance_today), view.findViewById<TextView>(R.id.glance_today_label).text.toString())
    assertEquals(View.VISIBLE, view.findViewById<View>(R.id.glance_unit).visibility)
    assertEquals(View.GONE, view.findViewById<View>(R.id.glance_week).visibility)
    val first = view.findViewById<ViewGroup>(R.id.glance_models).getChildAt(0)
    assertEquals("39K", first.findViewById<TextView>(R.id.glance_amount).text.toString())
  }

  @Test fun theSnapshotKeepsCostsAndRejectsBadOnes() {
    assertEquals(25.68, snapshot.cost!!, 0.0)
    assertEquals(7, snapshot.week!!.size)
    val again = requireNotNull(HomeSnapshot.decode(snapshot.encode()))
    assertEquals(snapshot.week, again.week)
    assertEquals(23.5, again.models[0].cost!!, 0.0)
    for (bad in listOf<JSONObject.() -> Unit>(
      { put("cost", -1) }, { put("cost", "1") }, { put("week", org.json.JSONArray(listOf(1, 2))) },
      { put("week", "x") }, { put("week", org.json.JSONArray(listOf(1, 2, 3, 4, 5, 6, Double.NaN.toString()))) },
    )) {
      assertNull(HomeSnapshot.decode(JSONObject(widgetFixture()).apply(bad).toString()))
    }
  }

  @Test fun aTallWidgetListsMoreRowsAndNamesHiddenTitlesByKind() {
    // MC-430: the fixture's rows are chat (hidden), bot "Build", loop "Sync", chat (hidden), loop "Docs".
    val view = render(440)
    val rows = view.findViewById<ViewGroup>(R.id.glance_rows)
    assertEquals(HomeSnapshot.MAX_TASKS, rows.childCount)
    val titles = (0 until rows.childCount).map { rows.getChildAt(it).findViewById<TextView>(R.id.glance_title).text.toString() }
    assertEquals(listOf("Chat 1", "Build", "Sync", "Chat 2", "Docs"), titles)
    val header = view.findViewById<View>(R.id.glance_header)
    assertTrue("the header stays at the top: ${header.top}", header.top <= 10)
    assertTrue("rows fit: ${rows.bottom}", view.findViewById<View>(R.id.glance_tasks).bottom <= 440)
  }

  @Test fun unsharedLimitsSayWhereToTurnThemOn() {
    val json = JSONObject(widgetFixture()).put("quotaState", "private").put("quotas", org.json.JSONArray()).toString()
    val data = requireNotNull(HomeSnapshot.decode(json))
    val view = render(316, data = data)
    val line = view.findViewById<TextView>(R.id.glance_limit_hint)
    assertEquals(View.VISIBLE, line.visibility)
    assertEquals(app.getString(R.string.mighty_glance_share_hint), line.text.toString())
    // MC-436 (C2): the rings keep their place, empty, with the period and "Off" instead of a paragraph.
    val rings = view.findViewById<ViewGroup>(R.id.glance_quotas)
    assertEquals(View.VISIBLE, rings.visibility)
    assertTrue(rings.childCount >= 1)
    val first = rings.getChildAt(0)
    assertEquals("–", first.findViewById<TextView>(R.id.glance_percent).text.toString())
    assertEquals(app.getString(R.string.mighty_glance_off), first.findViewById<TextView>(R.id.glance_reset).text.toString())
    // A short widget has no room for the line; the ring still says "Off".
    assertEquals(View.GONE, render(110, data = data).findViewById<View>(R.id.glance_limit_hint).visibility)
  }

  @Test @Config(qualifiers = "ko-rKR-mdpi")
  fun largerTextRetainsTheCountAttentionAndTimestamp() {
    val amount = render(128).findViewById<TextView>(R.id.glance_tokens)
    assertEquals("$25.68", amount.text.toString())
    val older = requireNotNull(HomeSnapshot.decode(JSONObject(widgetFixture()).apply { remove("cost") }.toString()))
    assertEquals("12.8만", render(128, data = older).findViewById<TextView>(R.id.glance_tokens).text.toString())
    for (scale in listOf(1f, 1.5f, 2f)) {
      RuntimeEnvironment.setFontScale(scale)
      for (height in listOf(110, 128, 250, 288, 316)) {
        val view = render(height, width = 230)
        val header = view.findViewById<View>(R.id.glance_header)
        val summary = view.findViewById<View>(R.id.glance_summary)
        val timestamp = view.findViewById<TextView>(R.id.glance_time)
        val waiting = view.findViewById<TextView>(R.id.glance_waiting)
        val size = "height=$height, scale=$scale"
        assertTrue(size, header.top >= 0 && summary.bottom <= height)
        assertTrue(size, timestamp.width > 0 && timestamp.layout.getEllipsisCount(0) == 0)
        assertTrue(size, waiting.width > 0 && waiting.text.contains("1"))
        if (waiting.layout.getEllipsisCount(0) > 0) {
          assertTrue(size, waiting.layout.getEllipsisStart(0) > waiting.text.indexOf('1'))
        }
        assertEquals("5", view.findViewById<TextView>(R.id.glance_count).text.toString())
      }
    }
  }

  // Native glyph measurements catch truncation that Robolectric's legacy text metrics miss.
  @Test @GraphicsMode(GraphicsMode.Mode.NATIVE)
  fun narrowHeadersShowTheWholeClockEvenWithAStaleLabel() {
    val clipped = mutableListOf<String>()
    // A two-digit hour in both 12- and 24-hour clocks, independent of the build machine's zone.
    val checked = Calendar.getInstance().apply {
      timeInMillis = now
      set(Calendar.HOUR_OF_DAY, 23)
    }.timeInMillis
    val data = snapshot.copy(updatedAt = checked)
    for (locale in listOf("en", "ko-rKR", "ja-rJP", "zh-rCN")) {
      RuntimeEnvironment.setQualifiers("$locale-mdpi")
      for (scale in listOf(1f, 1.3f, 1.5f, 2f)) {
        RuntimeEnvironment.setFontScale(scale)
        // MC-432: an old snapshot shows its age (minutes, then "Yesterday") and a refresh mark; the spoken header keeps the clock.
        for (minutes in listOf(0, 16, 180)) {
          val view = render(height = 128, width = 230, at = checked + minutes * 60_000L, data = data)
          val header = view.findViewById<View>(R.id.glance_header)
          val time = header.findViewById<TextView>(R.id.glance_time)
          val scope = header.findViewById<TextView>(R.id.glance_connected)
          val clock = DateFormat.getTimeFormat(app).format(Date(checked))
          val expected = when (minutes) {
            0 -> clock
            16 -> app.getString(R.string.mighty_glance_minutes_ago, "15") + " ↻"
            else -> "${app.getString(R.string.mighty_glance_yesterday)} ↻"
          }
          assertEquals(expected, time.text.toString())
          assertTrue(scope.text.contains("2/2"))
          assertTrue(header.contentDescription.contains(app.getString(R.string.mighty_glance_connected)))
          assertTrue(header.contentDescription.contains(clock))
          for (text in listOf(time, scope)) {
            if (text.width == 0 || text.layout.getEllipsisCount(0) != 0) {
              clipped += "$locale ${scale}x ${minutes}m '${text.text}' (${text.width}px)"
            }
          }
        }
      }
    }
    assertTrue(clipped.joinToString("\n"), clipped.isEmpty())
  }

  // A TextView can have a perfectly valid layout while the parent clips the lower half of its
  // glyphs. Check the actual line bounds and all visible ancestors, including both meters.
  private fun assertFitsVertically(view: View, case: String) {
    if (view.visibility != View.VISIBLE) return
    if (view is TextView && view.text.isNotEmpty()) {
      assertTrue("$case ${view.text}", view.height >= view.layout.getLineBottom(0))
    }
    if (view is ViewGroup) for (i in 0 until view.childCount) {
      val child = view.getChildAt(i)
      if (child.visibility != View.VISIBLE) continue
      assertTrue("$case ${child.id}", child.top >= 0 && child.bottom <= view.height)
      assertFitsVertically(child, case)
    }
  }

  @Test @GraphicsMode(GraphicsMode.Mode.NATIVE)
  fun everyHeightFitsTheSummaryAndAnyVisibleRows() {
    for (locale in listOf("en", "ko-rKR", "ja-rJP", "zh-rCN")) for (density in listOf("mdpi", "xxhdpi")) {
      RuntimeEnvironment.setQualifiers("$locale-$density")
      for (scale in listOf(1f, 1.05f, 1.1f, 1.15f, 1.2f, 1.3f, 1.5f, 2f)) {
        RuntimeEnvironment.setFontScale(scale)
        for (height in listOf(100, 110, 128, 250, 288, 316)) {
          val case = "$locale $density ${scale}x ${height}dp"
          val view = render(height, width = 230)
          assertFitsVertically(view, case)
          for (id in listOf(R.id.glance_count, R.id.glance_tokens, R.id.glance_waiting, R.id.glance_active_label)) {
            val label = view.findViewById<TextView>(id)
            assertTrue(case, label.visibility == View.VISIBLE && label.width > 0)
            assertEquals("$case ${label.text}", 0, label.layout.getEllipsisCount(0))
          }
          val percent = view.findViewById<ViewGroup>(R.id.glance_quotas).getChildAt(0).findViewById<TextView>(R.id.glance_percent)
          assertEquals("$case ${percent.text}", 0, percent.layout.getEllipsisCount(0))
        }
      }
    }
  }

  // MC-436: height the content does not use goes to the alert, the chart and then even gaps, not to an empty bottom.
  @Test @GraphicsMode(GraphicsMode.Mode.NATIVE)
  fun spareHeightGoesToTheChartAndTheGaps() {
    val one = org.json.JSONArray().put(JSONObject(widgetFixture()).getJSONArray("tasks").getJSONObject(1))
    val few = requireNotNull(HomeSnapshot.decode(JSONObject(widgetFixture()).put("active", 1).put("tasks", one).toString()))
    for (locale in listOf("en", "ko-rKR", "ja-rJP", "zh-rCN")) {
      RuntimeEnvironment.setQualifiers("$locale-xxhdpi")
      RuntimeEnvironment.setFontScale(1f)
      for (height in listOf(160, 180, 200, 250, 316, 440)) for (width in listOf(230, 320)) for (data in listOf(snapshot, few)) {
        val case = "$locale ${height}dp ${width}dp ${data.tasks.size} tasks"
        assertFitsVertically(render(height, width = width, data = data), case)
      }
    }
    // MC-473: a step or two larger system text (1.1 on Samsung, 1.15 and 1.3 on Pixel) still fits with its own gaps.
    for (locale in listOf("en", "ko-rKR", "ja-rJP", "zh-rCN")) for (density in listOf("mdpi", "xxhdpi")) {
      RuntimeEnvironment.setQualifiers("$locale-$density")
      for (scale in listOf(1.1f, 1.15f, 1.2f, 1.3f)) {
        RuntimeEnvironment.setFontScale(scale)
        for (height in listOf(100, 110, 128, 160, 180, 200, 250, 288, 316, 440)) for (width in listOf(230, 320)) {
          for (data in listOf(snapshot, few)) {
            assertFitsVertically(render(height, width = width, data = data), "$locale $density ${scale}x ${height}dp ${width}dp ${data.tasks.size} tasks")
          }
        }
      }
    }
    RuntimeEnvironment.setFontScale(1f)
    RuntimeEnvironment.setQualifiers("en-mdpi")
    // A 4×2 widget with no room for a row centres the summary under the header.
    val short = render(180)
    assertEquals(View.VISIBLE, short.findViewById<View>(R.id.glance_gap_top).visibility)
    assertEquals(View.GONE, short.findViewById<View>(R.id.glance_tasks).visibility)
    // One task leaves room for the week chart below 316dp and for gaps around it.
    val list = render(250, data = few)
    assertEquals(View.VISIBLE, list.findViewById<View>(R.id.glance_gap_middle).visibility)
    assertEquals(1, list.findViewById<ViewGroup>(R.id.glance_rows).childCount)
    assertEquals(View.VISIBLE, render(288, data = few).findViewById<View>(R.id.glance_week).visibility)
    // A list that fills the widget keeps no gaps.
    val full = render(440)
    assertEquals(HomeSnapshot.MAX_TASKS, full.findViewById<ViewGroup>(R.id.glance_rows).childCount)
    assertEquals(View.GONE, full.findViewById<View>(R.id.glance_gap_top).visibility)
    // The settings path needs a wide widget; a narrow one says "Off" under the ring only.
    val json = JSONObject(widgetFixture()).put("quotaState", "private").put("quotas", org.json.JSONArray()).toString()
    val off = requireNotNull(HomeSnapshot.decode(json))
    assertEquals(View.GONE, render(316, width = 230, data = off).findViewById<View>(R.id.glance_limit_hint).visibility)
  }

  /**
   * MC-473: one or two steps larger system text keeps the C2 composition where it fits: the day's cost label, both models,
   * the reset notes under the rings, the week chart and the alert on a 4×4 widget, and gaps instead of an empty bottom.
   */
  @Test @GraphicsMode(GraphicsMode.Mode.NATIVE) @Config(qualifiers = "ko-rKR-xxhdpi")
  fun slightlyLargerTextKeepsTheC2Composition() {
    for (scale in listOf(1.1f, 1.15f)) {
      RuntimeEnvironment.setFontScale(scale)
      val view = render(316)
      val case = "${scale}x"
      assertEquals(case, "오늘 비용", view.findViewById<TextView>(R.id.glance_today_label).text.toString())
      assertEquals(case, 2, view.findViewById<ViewGroup>(R.id.glance_models).childCount)
      assertEquals(case, View.VISIBLE, view.findViewById<View>(R.id.glance_week).visibility)
      assertEquals(case, View.VISIBLE, view.findViewById<View>(R.id.glance_limit_alert).visibility)
      val quotas = view.findViewById<ViewGroup>(R.id.glance_quotas)
      for (i in 0..1) assertEquals(case, View.VISIBLE, quotas.getChildAt(i).findViewById<View>(R.id.glance_reset).visibility)
      assertTrue(case, view.findViewById<ViewGroup>(R.id.glance_rows).childCount >= 1)
      assertFitsVertically(view, case)
    }
    // A short list spreads the rest of the height instead of leaving the bottom empty.
    RuntimeEnvironment.setFontScale(1.1f)
    val idle = requireNotNull(HomeSnapshot.decode(JSONObject(widgetFixture()).put("active", 0).put("needsAttention", 0)
      .put("tasks", org.json.JSONArray()).toString()))
    for (height in listOf(316, 440)) {
      val spread = render(height, data = idle)
      assertEquals("${height}dp", View.VISIBLE, spread.findViewById<View>(R.id.glance_gap_bottom).visibility)
      assertEquals("${height}dp", View.VISIBLE, spread.findViewById<View>(R.id.glance_week).visibility)
    }
    // 1.3 keeps the label, the models and the notes; the rows and the chart show where they still fit.
    RuntimeEnvironment.setFontScale(1.3f)
    val view = render(316)
    assertEquals("오늘 비용", view.findViewById<TextView>(R.id.glance_today_label).text.toString())
    assertEquals(2, view.findViewById<ViewGroup>(R.id.glance_models).childCount)
    assertEquals(View.VISIBLE, view.findViewById<ViewGroup>(R.id.glance_quotas).getChildAt(0).findViewById<View>(R.id.glance_reset).visibility)
    assertTrue(view.findViewById<ViewGroup>(R.id.glance_rows).childCount >= 1)
    assertFitsVertically(view, "1.3x")
    // From 1.35 the widget shrinks as before.
    RuntimeEnvironment.setFontScale(1.35f)
    val large = render(316)
    assertEquals(0, large.findViewById<ViewGroup>(R.id.glance_models).childCount)
    assertEquals(View.GONE, large.findViewById<View>(R.id.glance_week).visibility)
  }

  @Test @GraphicsMode(GraphicsMode.Mode.NATIVE)
  fun unsharedLimitsKeepTheShapeAtEveryHeight() {
    // MC-436 (C2): empty rings and the one-line path fit wherever the shared rings did.
    val json = JSONObject(widgetFixture()).put("quotaState", "private").put("quotas", org.json.JSONArray()).toString()
    val data = requireNotNull(HomeSnapshot.decode(json))
    for (locale in listOf("en", "ko-rKR", "ja-rJP", "zh-rCN")) for (density in listOf("mdpi", "xxhdpi")) {
      RuntimeEnvironment.setQualifiers("$locale-$density")
      for (scale in listOf(1f, 1.1f, 1.3f, 2f)) {
        RuntimeEnvironment.setFontScale(scale)
        for (height in listOf(100, 110, 128, 150, 160, 180, 250, 288, 316, 440)) for (width in listOf(230, 320)) {
          val case = "$locale $density ${scale}x ${height}dp ${width}dp"
          val view = render(height, width = width, data = data)
          assertFitsVertically(view, case)
          val percent = view.findViewById<ViewGroup>(R.id.glance_quotas).getChildAt(0).findViewById<TextView>(R.id.glance_percent)
          assertEquals(case, "–", percent.text.toString())
        }
      }
    }
  }

  @Test @GraphicsMode(GraphicsMode.Mode.NATIVE) @Config(qualifiers = "ko-rKR-xxhdpi")
  fun aNarrowWidgetShowsOneRingAndLargeTextKeepsTheFullSpokenMeaning() {
    val view = render(height = 128, width = 230)
    val quotas = view.findViewById<ViewGroup>(R.id.glance_quotas)
    assertEquals(1, quotas.childCount)
    for ((id, expected) in listOf(R.id.glance_label to "Codex 5시간", R.id.glance_percent to "72%")) {
      val label = quotas.getChildAt(0).findViewById<TextView>(id)
      assertEquals(expected, label.text.toString())
      assertEquals(0, label.layout.getEllipsisCount(0))
    }
    assertTrue(quotas.getChildAt(0).findViewById<TextView>(R.id.glance_reset).text.endsWith("초기화"))
    assertEquals("확인 1", view.findViewById<TextView>(R.id.glance_waiting).text.toString())
    assertTrue(view.findViewById<View>(R.id.glance_usage).contentDescription.contains("5시간"))
    RuntimeEnvironment.setFontScale(2f)
    val large = render(height = 128, width = 230)
    assertEquals(View.GONE, large.findViewById<View>(R.id.glance_today_label).visibility)
    assertEquals("비용", render(height = 250, width = 230).findViewById<TextView>(R.id.glance_today_label).text.toString())
    assertEquals("1", large.findViewById<TextView>(R.id.glance_waiting).text.toString())
    assertEquals(View.GONE, large.findViewById<View>(R.id.glance_unit).visibility)
    assertTrue(large.findViewById<View>(R.id.glance_activity).contentDescription.contains("확인 필요 1"))
    assertTrue(large.findViewById<View>(R.id.glance_today).contentDescription.contains("오늘 비용 $25.68"))
    assertTrue(large.findViewById<View>(R.id.glance_today).contentDescription.contains("Sonnet $23.50").not())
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
    assertTrue(MightyHomeWidget.setSnapshot(app, current))
    assertEquals("5", widgets.getViewFor(id).findViewById<TextView>(R.id.glance_count).text.toString())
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
    val current = JSONObject(widgetFixture()).put("updatedAt", System.currentTimeMillis()).toString()
    assertTrue(MightyHomeWidget.setSnapshot(app, current))
    for (id in ids) {
      val view = manager.getViewFor(id)
      assertEquals("5", view.findViewById<TextView>(R.id.glance_count).text.toString())
    }
    val cache = app.noBackupFilesDir.resolve("mighty-glance-v1.json")
    assertFalse(cache.readText().contains("not-for-the-widget"))
    assertFalse(MightyHomeWidget.setSnapshot(app, "{"))
    assertFalse(cache.exists())
    assertTrue(MightyHomeWidget.setSnapshot(app, current))
    assertTrue(MightyHomeWidget.setSnapshot(app, null))
    assertFalse(cache.exists())
    for (id in ids) {
      assertEquals(View.GONE, manager.getViewFor(id).findViewById<View>(R.id.glance_summary).visibility)
    }
  }

  @Test fun linksAreReadOnlyAndBoundToTheApp() {
    val view = render(316)
    val links = mapOf(
      R.id.glance_more to "mightycode://glance",
      R.id.glance_activity to "mightycode://glance",
      R.id.glance_usage to "mightycode://glance?view=usage",
      R.id.glance_today to "mightycode://glance?view=usage",
      R.id.glance_week to "mightycode://glance?view=usage",
      R.id.glance_task to "mightycode://glance?task=AB_123456789",
    )
    for ((id, expected) in links) {
      assertTrue(view.findViewById<View>(id).performClick())
      val intent = shadowOf(app).nextStartedActivity
      assertEquals(app.packageName, intent.`package`)
      assertEquals(expected, intent.dataString)
    }
  }

  @Test fun launcherReapplicationDropsStaleAndRevokedInformation() {
    val view = render(316)
    val rows = view.findViewById<ViewGroup>(R.id.glance_rows)
    assertEquals(2, rows.childCount)
    HomeWidgetViews(app, snapshot, now + 3_600_000).render(316, 1f).reapply(app, view)
    assertEquals(0, rows.childCount)
    // MC-432: an hour later the limit stays (this narrow render has room for one ring); only the task list gives way.
    assertEquals(1, view.findViewById<ViewGroup>(R.id.glance_quotas).childCount)
    assertEquals(2, view.findViewById<ViewGroup>(R.id.glance_models).childCount)
    HomeWidgetViews(app, null, now).render(316, 1f).reapply(app, view)
    assertEquals(View.GONE, view.findViewById<View>(R.id.glance_summary).visibility)
    assertEquals(View.GONE, view.findViewById<View>(R.id.glance_connected).visibility)
    assertEquals(0, view.findViewById<ViewGroup>(R.id.glance_models).childCount)
    assertEquals(View.VISIBLE, view.findViewById<View>(R.id.glance_empty).visibility)
  }

  // MC-432: the app refreshes the widget only while it is open. Old values stay with their day and age.
  @Test @Config(qualifiers = "ko-rKR-mdpi")
  fun anOldSnapshotKeepsItsValuesWithTheirDayAndAge() {
    val day = 86_400_000L
    val base = Calendar.getInstance().apply {
      timeInMillis = now
      set(Calendar.HOUR_OF_DAY, 10)
      set(Calendar.MINUTE, 0)
      set(Calendar.SECOND, 0)
      set(Calendar.MILLISECOND, 0)
    }.timeInMillis
    val midnight = Calendar.getInstance().apply {
      timeInMillis = HomeSnapshot.startOfDay(base)
      add(Calendar.DAY_OF_MONTH, 1)
    }.timeInMillis
    val data = snapshot.copy(
      updatedAt = base,
      todayUntil = midnight,
      quotas = listOf(
        snapshot.quotas[0].copy(measuredAt = base - 300_000, resetsAt = base + 1_800_000),
        snapshot.quotas[1].copy(measuredAt = base, resetsAt = base + 3 * day),
      ),
    )
    fun text(view: View, id: Int) = view.findViewById<TextView>(id).text.toString()
    fun cell(view: View, i: Int) = view.findViewById<ViewGroup>(R.id.glance_quotas).getChildAt(i)

    // 90 minutes later: the same day. The cost and counts stay, one limit was reset, the other is muted with its age.
    val later = render(316, at = base + 90 * 60_000L, data = data)
    assertEquals("오늘 비용", text(later, R.id.glance_today_label))
    assertEquals("$25.68", text(later, R.id.glance_tokens))
    assertEquals("5", text(later, R.id.glance_count))
    assertEquals(View.VISIBLE, later.findViewById<View>(R.id.glance_waiting).visibility)
    assertEquals("1시간 전 ↻", text(later, R.id.glance_time))
    assertEquals(0, later.findViewById<ViewGroup>(R.id.glance_rows).childCount)
    assertEquals(app.getString(R.string.mighty_glance_refresh), text(later, R.id.glance_more_count))
    assertEquals("—", text(cell(later, 0), R.id.glance_percent))
    assertEquals("초기화됨", text(cell(later, 0), R.id.glance_reset))
    assertEquals("86%", text(cell(later, 1), R.id.glance_percent))
    assertEquals("1시간 전", text(cell(later, 1), R.id.glance_reset))
    assertEquals(View.VISIBLE, cell(later, 1).findViewById<View>(R.id.glance_ring_old).visibility)
    assertEquals(View.GONE, cell(later, 1).findViewById<View>(R.id.glance_ring_warn).visibility)
    assertEquals(View.GONE, later.findViewById<View>(R.id.glance_limit_alert).visibility)
    assertEquals(View.VISIBLE, later.findViewById<View>(R.id.glance_week).visibility)
    assertTrue(later.findViewById<View>(R.id.glance_activity).contentDescription.contains("기준"))

    // The next morning: yesterday's cost, the week moved on with today not seen yet.
    val morning = render(316, at = midnight + 8 * 3_600_000L, data = data)
    assertEquals("어제 비용", text(morning, R.id.glance_today_label))
    assertEquals("$25.68", text(morning, R.id.glance_tokens))
    assertEquals("어제 ↻", text(morning, R.id.glance_time))
    assertEquals("어제", text(cell(morning, 1), R.id.glance_reset))
    val week = morning.findViewById<View>(R.id.glance_week)
    assertEquals(View.VISIBLE, week.visibility)
    assertTrue(week.contentDescription.endsWith("오늘 확인 불가"))
    assertTrue(week.contentDescription.startsWith("지난 7일. $15.70"))

    // A week and more later the chart has nothing left to show; the cost names its day.
    val gone = render(316, at = base + 9 * day, data = data)
    assertEquals(View.GONE, gone.findViewById<View>(R.id.glance_week).visibility)
    assertTrue(text(gone, R.id.glance_today_label).endsWith(" 비용"))
    assertEquals("$25.68", text(gone, R.id.glance_tokens))
  }
}
