package dev.mightycode.liveprogress

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import java.util.TimeZone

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
    assertEquals(listOf(HomeSnapshot.Steps(3, 7), null, HomeSnapshot.Steps(4, 6), null, null), snapshot.tasks.map { it.steps })
    val stored = snapshot.encode()
    assertFalse(stored.contains("unshared-extra"))
    assertFalse(stored.contains("not-for-the-widget"))
    assertEquals(snapshot, HomeSnapshot.decode(stored))
  }

  // MC-570: a plan's place is whole and in order, or the snapshot is not one of ours.
  @Test fun rejectsStepsThatMakeNoSense() {
    for (bad in listOf(""""step":3""", """"total":3""", """"step":0,"total":3""", """"step":4,"total":3""", """"step":1,"total":10000""", """"step":"1","total":3""")) {
      val task = JSONArray("""[{"key":"AB_123456789","waiting":false,$bad}]""")
      assertNull(bad, HomeSnapshot.decode(JSONObject(input).put("tasks", task).toString()))
    }
  }

  @Test fun measurementResetStaleAndDayBoundariesAreIndependent() {
    val changes = generateSequence(now) { snapshot.nextChange(it) }.drop(1).take(40).map { it - now }.toList()
    assertEquals(changes.sorted().distinct(), changes)
    // Stale limit, stale snapshot, a limit's reset, the task list's end, the computer's midnight and the other reset.
    for (moment in listOf(600_000L, 900_000L, 1_800_000L, 3_600_000L, 7_200_000L, 10_000_000L)) {
      assertTrue("$moment in $changes", moment in changes)
    }
    // The age label moves every five minutes in the first hour.
    assertTrue(changes.filter { it in 900_000L..3_600_000L }.zipWithNext().all { (a, b) -> b - a <= 300_000L })
    assertEquals(now + 600_000, snapshot.quotas.first().staleAt)
    assertFalse(snapshot.stale(now + 899_999))
    assertTrue(snapshot.stale(now + 900_000))
    assertTrue(snapshot.showTasks(now + 3_599_999))
    assertFalse(snapshot.showTasks(now + 3_600_000))
    // MC-432: amounts and limits stay; their day and reset state change instead.
    assertTrue(snapshot.showTokens())
    assertTrue(snapshot.showCost())
    assertEquals(0, snapshot.daysBehind(now + 7_199_999))
    assertEquals(1, snapshot.daysBehind(now + 7_200_000))
    assertEquals(HomeSnapshot.WEEK_DAYS + 1, snapshot.daysBehind(now + 30 * 86_400_000L))
    assertFalse(snapshot.quotas.first().reset(now + 1_799_999))
    assertTrue(snapshot.quotas.first().reset(now + 1_800_000))
    assertFalse(snapshot.quotas.last().reset(now + 1_800_000))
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
    assertFalse(offline.showTokens())
    // MC-432: with no computer online the header still shows the snapshot's age, so the next age step is scheduled.
    val next = requireNotNull(offline.nextChange(now))
    assertTrue(next > now && next <= now + HomeSnapshot.STALE_AFTER)
    val aged = requireNotNull(HomeSnapshot.decode(JSONObject(offline.encode()).put("updatedAt", now - 20 * 60_000L).toString()))
    val step = requireNotNull(aged.nextChange(now))
    assertTrue(step > now && step <= now + 5 * 60_000L)
  }

  /**
   * MC-434: the computer's later midnights in its own calendar, whatever the phone's zone: across a daylight saving change
   * (New York), a clock that moves forward at midnight (Chile, Egypt) and one that moves back (Chile in April). The
   * expected instants come from Python's zoneinfo, not from the code under test.
   */
  @Test fun theComputersMidnightsFollowItsOwnCalendar() {
    val cases = listOf(
      "America/Santiago" to listOf(1788580800000, 1788667200000, 1788750000000, 1788836400000),
      "America/New_York" to listOf(1772859600000, 1772946000000, 1773028800000, 1773115200000),
      "Africa/Cairo" to listOf(1776895200000, 1776981600000, 1777064400000, 1777150800000),
      "America/Santiago" to listOf(1775271600000, 1775361600000, 1775448000000, 1775534400000),
    )
    val phone = TimeZone.getDefault()
    try {
      for ((zone, ends) in cases) for (here in listOf("Asia/Seoul", "UTC", "Pacific/Auckland", zone)) {
        TimeZone.setDefault(TimeZone.getTimeZone(here))
        val data = snapshot.copy(updatedAt = ends[0] - 3 * 3_600_000L, todayUntil = ends[0], timeZone = zone, quotas = emptyList())
        val case = "$zone on a phone in $here"
        ends.forEachIndexed { k, end ->
          assertEquals("$case before end $k", k, data.daysBehind(end - 1))
          assertEquals("$case at end $k", k + 1, data.daysBehind(end))
        }
        // The widget redraws at each of them.
        val redraws = generateSequence(ends[0] - 1) { data.nextChange(it) }.takeWhile { it <= ends.last() }.toSet()
        for (end in ends) assertTrue("$case redraws at $end", end in redraws)
      }
    } finally {
      TimeZone.setDefault(phone)
    }
    // A computer without an IANA name sends its offset; an unknown name falls back to the phone's calendar.
    assertEquals(9 * 3_600_000, HomeSnapshot.zone("UTC+09:00")?.rawOffset)
    assertEquals(-(3 * 3_600_000 + 1_800_000), HomeSnapshot.zone("UTC-03:30")?.rawOffset)
    assertNull(HomeSnapshot.zone("Mars/Olympus"))
    assertNull(HomeSnapshot.decode(JSONObject(input).put("timeZone", "Asia/Seoul\n").toString()))
    val stored = requireNotNull(HomeSnapshot.decode(JSONObject(input).put("timeZone", "Asia/Seoul").toString()))
    assertEquals("Asia/Seoul", HomeSnapshot.decode(stored.encode())?.timeZone)
  }
}
