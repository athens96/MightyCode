package dev.mightycode.liveprogress

import android.app.Application
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.Context
import android.service.notification.StatusBarNotification
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.TextView
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/** MC-569: a card each, or one board, from the same payloads; what a question's card keeps, and when it goes. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class LiveCardNotifierTest {
  private val app: Application = RuntimeEnvironment.getApplication()
  private val manager = app.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager

  @Before
  fun allow() {
    shadowOf(app).grantPermissions(android.Manifest.permission.POST_NOTIFICATIONS)
    for ((id, level) in listOf("live" to 2, "work" to 3, "attention" to 4)) {
      manager.createNotificationChannel(NotificationChannel(id, id, level))
    }
  }

  private fun payload(session: String, phase: String = "working", extra: Map<String, Any?> = emptyMap()): Map<String, Any?> {
    val active = phase != "completed" && phase != "failed"
    return mapOf(
      "id" to "live:mac:$session", "tag" to "mighty-live", "channelId" to "live", "title" to "Task $session",
      "phase" to phase, "stepTitle" to "Step", "ringText" to "3/7", "ringPercent" to 36, "bar" to "ddcpppp",
      "ongoing" to active, "requestPromotedOngoing" to active, "autoCancel" to !active, "onlyAlertOnce" to true,
      "timeoutAfterMs" to if (active) 600_000 else 0, "groupId" to "mac", "sortKey" to "1-$session",
      "deepLink" to "mightycode://host/mac/session/$session", "layout" to "cards",
      "actions" to listOf(mapOf("id" to "stop", "title" to "Stop"), mapOf("id" to "open", "title" to "Open")),
      "target" to mapOf("storageId" to "mac", "sessionId" to session),
      "texts" to mapOf(
        "groupTasks" to "{count} tasks", "sending" to "Sending", "boardWaiting" to "waiting {count}", "boardRunning" to "running {count}",
        "boardDone" to "done {count}", "boardFailed" to "failed {count}", "boardMore" to "{count} more",
      ),
    ) + extra
  }

  private fun question(session: String, extra: Map<String, Any?> = emptyMap()) = payload(
    session, "waiting",
    mapOf(
      "channelId" to "attention", "onlyAlertOnce" to false, "timeoutAfterMs" to 0, "question" to "Which colour?", "sortKey" to "0-$session",
      "actions" to listOf(
        mapOf("id" to "option0", "title" to "Blue"), mapOf("id" to "option1", "title" to "Red"),
        mapOf("id" to "answerText", "title" to "Write"), mapOf("id" to "open", "title" to "Open"),
      ),
      "target" to mapOf("storageId" to "mac", "sessionId" to session, "requestId" to "q1", "runId" to "r1"),
    ) + extra,
  )

  private fun post(payload: Map<String, Any?>) = assertTrue(LiveCardNotifier.post(app, LiveCard(payload), fromApp = true))
  private fun tagged(tag: String): List<StatusBarNotification> = manager.activeNotifications.filter { it.tag == tag }
  private fun board(): Notification = tagged("mighty-live-board").single().notification

  private fun texts(notification: Notification): List<String> {
    fun collect(group: ViewGroup): List<String> = (0 until group.childCount).flatMap { i ->
      when (val child = group.getChildAt(i)) {
        is ViewGroup -> collect(child)
        is TextView -> if (child.visibility == android.view.View.VISIBLE) listOf(child.text.toString()) else emptyList()
        else -> emptyList()
      }
    }
    @Suppress("DEPRECATION")
    val view = notification.bigContentView.apply(app, FrameLayout(app))
    return collect(FrameLayout(app).apply { addView(view) })
  }

  @Test
  fun `a question turns the task's card into it, with typed text as one of its buttons`() {
    post(payload("a"))
    post(question("a"))
    val shown = tagged("mighty-live").single().notification
    assertEquals("attention", shown.channelId)
    assertEquals(0, shown.flags and Notification.FLAG_ONLY_ALERT_ONCE)
    assertEquals(0L, shown.timeoutAfter)
    assertEquals(listOf("Blue", "Red", "Write"), shown.actions.map { it.title.toString() })
    assertNull(shown.actions[0].remoteInputs)
    assertEquals("text", shown.actions[2].remoteInputs.single().resultKey)
  }

  @Test
  fun `an update that only says it waits leaves the question, one that runs takes it over`() {
    post(question("a"))
    post(payload("a", "waiting"))
    assertEquals("q1", LiveCardNotifier.asking(app).single().target.requestId)
    post(payload("a"))
    assertTrue(LiveCardNotifier.asking(app).isEmpty())
    assertEquals("working", LiveCardNotifier.shown(app, "live:mac:a", "mighty-live")!!.first.phase)
  }

  @Test
  fun `an answered question asks no more, and goes by itself when its run says nothing`() {
    post(question("a"))
    assertFalse(LiveCardNotifier.showOutcome(app, "live:mac:a", "mighty-live", "Answered", false, "other"))
    assertTrue(LiveCardNotifier.showOutcome(app, "live:mac:a", "mighty-live", "Answered", false, "q1"))
    assertTrue(LiveCardNotifier.asking(app).isEmpty())
    val shown = tagged("mighty-live").single().notification
    assertEquals(5 * 60_000L, shown.timeoutAfter)
    assertEquals(listOf("Open"), shown.actions.map { it.title.toString() })
    assertTrue(shown.flags and Notification.FLAG_ONLY_ALERT_ONCE != 0)
  }

  @Test
  fun `taking every card away leaves the ones that ask`() {
    for (layout in listOf("cards", "board")) {
      val drawn = mapOf("layout" to layout)
      post(payload("a", extra = drawn))
      post(question("b", drawn))
      post(payload("c", extra = drawn))
      assertTrue(LiveCardNotifier.cancelAll(app))
      assertEquals(layout, listOf("live:mac:b"), LiveCardNotifier.asking(app).map { it.id })
      val left = tagged("mighty-live").single().notification
      assertEquals(layout, listOf("Blue", "Red", "Write"), left.actions.map { it.title.toString() })
      assertTrue(layout, manager.activeNotifications.size == 1)

      LiveCardNotifier.showOutcome(app, "live:mac:b", "mighty-live", "Answered", false, "q1")
      assertTrue(LiveCardNotifier.cancelAll(app))
      assertTrue(layout, manager.activeNotifications.isEmpty())
    }
  }

  @Test
  fun `two tasks are two cards, or one board that asks for the one that waits`() {
    post(payload("a"))
    post(payload("b"))
    assertEquals(2, tagged("mighty-live").size)
    assertTrue(tagged("mighty-live-board").isEmpty())

    assertTrue(LiveCardNotifier.setLayout(app, "board"))
    assertTrue(tagged("mighty-live").isEmpty())
    assertTrue(tagged("mighty-live-summary").isEmpty())
    assertEquals("live", board().channelId)
    assertEquals(listOf("running 2"), texts(board()).take(1))

    post(question("c", mapOf("layout" to "board")))
    post(payload("d", "completed", mapOf("layout" to "board", "ringText" to "7/7")))
    assertEquals(listOf("waiting 1 · running 2 · done 1", "Which colour?", "Task c", "3/7"), texts(board()).take(4))
    assertEquals(listOf("Blue", "Red", "Write"), board().actions.map { it.title.toString() })

    LiveCardNotifier.setLayout(app, "cards")
    assertTrue(tagged("mighty-live-board").isEmpty())
    assertEquals(4, tagged("mighty-live").size)
    assertEquals("q1", LiveCardNotifier.asking(app).single().target.requestId)
  }

  @Test
  fun `the board sounds for its own news only, and one task left is a card again`() {
    val onBoard = mapOf("layout" to "board")
    post(payload("a", extra = onBoard))
    post(question("b", onBoard))
    assertEquals(0, board().flags and Notification.FLAG_ONLY_ALERT_ONCE)
    assertEquals("attention", board().channelId)
    post(payload("a", extra = onBoard))
    assertTrue(board().flags and Notification.FLAG_ONLY_ALERT_ONCE != 0)
    assertEquals(Notification.GROUP_ALERT_SUMMARY, board().groupAlertBehavior)

    LiveCardNotifier.cancel(app, "live:mac:a", "mighty-live")
    assertTrue(tagged("mighty-live-board").isEmpty())
    val left = tagged("mighty-live").single().notification
    assertEquals(Notification.GROUP_ALERT_SUMMARY, left.groupAlertBehavior)
    LiveCardNotifier.cancel(app, "live:mac:b", "mighty-live")
    assertTrue(manager.activeNotifications.isEmpty())
  }

  @Test
  fun `a task whose time ran out leaves the board`() {
    val onBoard = mapOf("layout" to "board")
    post(payload("a", extra = onBoard + ("timeoutAfterMs" to 1)))
    post(payload("b", extra = onBoard))
    post(question("c", onBoard))
    Thread.sleep(5)
    LiveCardNotifier.prune(app)
    assertFalse("Task a" in texts(board()))
    assertTrue("Task b" in texts(board()))
  }

  @Test
  fun `with more than five tasks a running card does not open`() {
    for (i in 1..5) post(payload("t$i"))
    post(question("ask"))
    post(payload("t1"))
    val cards = tagged("mighty-live").associateBy { LiveCard.fromJson(it.notification.extras.getString("dev.mightycode.liveprogress.payload"))!!.id }
    @Suppress("DEPRECATION")
    assertNull(cards.getValue("live:mac:t1").notification.bigContentView)
    @Suppress("DEPRECATION")
    assertNotNull(cards.getValue("live:mac:ask").notification.bigContentView)
  }
}
