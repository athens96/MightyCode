package dev.mightycode.liveprogress

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

internal fun widgetFixture() =
  requireNotNull(HomeSnapshot::class.java.getResourceAsStream("/home-snapshot-v1.json")).bufferedReader().use { it.readText() }

class HomeSnapshotTest {
  private val input = widgetFixture()
  private val snapshot = requireNotNull(HomeSnapshot.decode(input))
  private val now = snapshot.updatedAt

  @Test fun allowlistedRoundTrip() {
    assertEquals(128_000L, snapshot.tokens)
    assertEquals(2, snapshot.models.size)
    assertEquals(3, snapshot.modelCount)
    assertEquals(2, snapshot.connected)
    assertEquals(5, snapshot.active)
    assertEquals(1, snapshot.needsAttention)
    assertEquals(5, snapshot.tasks.size)
    assertEquals(listOf("session", "bot", "loop", "session", "loop"), snapshot.tasks.map { it.kind })
    assertTrue(snapshot.tasks.first().waiting)
    assertNull(snapshot.tasks.first().title)
    val stored = snapshot.encode()
    assertFalse(stored.contains("unshared-extra"))
    assertFalse(stored.contains("not-for-the-widget"))
    assertEquals(snapshot, HomeSnapshot.decode(stored))
  }

  @Test fun measurementResetStaleAndDayBoundariesAreIndependent() {
    val changes = generateSequence(now) { snapshot.nextChange(it) }.drop(1).take(10).map { it - now }.toList()
    assertEquals(listOf(600_000L, 900_000L, 1_800_000L, 3_600_000L, 7_200_000L), changes)
    assertEquals(now + 600_000, snapshot.quotas.first().staleAt)
    assertFalse(snapshot.stale(now + 899_999))
    assertTrue(snapshot.stale(now + 900_000))
    assertTrue(snapshot.showTasks(now + 3_599_999))
    assertFalse(snapshot.showTasks(now + 3_600_000))
    assertTrue(snapshot.showTokens(now + 7_199_999))
    assertFalse(snapshot.showTokens(now + 7_200_000))
    assertEquals(2, snapshot.visibleQuotas(now + 1_799_999).size)
    assertEquals(1, snapshot.visibleQuotas(now + 1_800_000).size)
    assertTrue(snapshot.visibleQuotas(now + 3_600_000).isEmpty())
  }

  @Test fun rejectsInvalidShapeOversizeAndUnsafeLabels() {
    val invalid = listOf(
      "version" to 2, "active" to -1, "active" to 0, "needsAttention" to 6, "tokens" to -1,
      "connected" to 3, "connected" to 0, "quotaState" to "private",
      "models" to JSONArray(List(3) { JSONObject("""{"label":"Model","tokens":1}""") }),
      "quotas" to JSONArray("""[{"label":"App","period":"7d","usedPercent":101,"measuredAt":$now}]"""),
      "tasks" to JSONArray("""[{"key":"../../private","waiting":false}]"""),
      "tasks" to JSONArray("""[{"key":"opaque-key","title":"/private/file","waiting":true}]"""),
    )
    for ((key, value) in invalid) assertNull(HomeSnapshot.decode(JSONObject(input).put(key, value).toString()))
    assertNull(HomeSnapshot.decode(" ".repeat(16_385)))
  }

  @Test fun distinguishesZeroFromDisconnected() {
    val empty = JSONObject(input).put("active", 0).put("tasks", JSONArray()).put("needsAttention", 0)
      .put("tokens", 0).put("modelCount", 0).put("models", JSONArray()).put("quotas", JSONArray()).put("quotaState", "private")
    val idle = requireNotNull(HomeSnapshot.decode(empty.toString()))
    assertTrue(idle.showTasks(now))
    assertEquals(0, idle.active)
    assertEquals(0L, idle.tokens)
    assertEquals("private", idle.quotaState)
    val offline = requireNotNull(HomeSnapshot.decode(empty.put("connected", 0).put("tokens", JSONObject.NULL).put("cost", JSONObject.NULL).put("week", JSONObject.NULL).toString()))
    assertFalse(offline.showTasks(now))
    assertFalse(offline.showTokens(now))
    assertNull(offline.nextChange(now))
  }
}
