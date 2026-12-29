package dev.mightycode.liveprogress

import java.util.Calendar
import java.util.TimeZone
import org.json.JSONArray
import org.json.JSONObject

/** MC-418. A presentation-only snapshot. No prompts, paths, account identifiers or credentials in storage. */
internal data class HomeSnapshot(
  val updatedAt: Long,
  val connected: Int,
  val totalHosts: Int,
  val active: Int,
  val needsAttention: Int,
  val tokens: Long?,
  /** MC-431: today's cost in USD (shown before tokens) and the last seven days' cost, today last; null from an older phone app. */
  val cost: Double? = null,
  val week: List<Double>? = null,
  val todayUntil: Long?,
  val modelCount: Int,
  val models: List<Model>,
  val quotas: List<Quota>,
  val quotaState: String,
  val tasks: List<TaskRow>,
  /**
   * MC-434: the computer's time zone (an IANA name, or "UTC+09:00" when it has none), so its later midnights are counted
   * in its own calendar; null from an older phone app, which counts them in the phone's.
   */
  val timeZone: String? = null,
) {
  data class Model(val label: String, val tokens: Long, val cost: Double? = null)
  /** MC-430: `kind` (session, bot or loop) names a row whose title is hidden; it says nothing about the task itself. */
  data class TaskRow(
    val key: String,
    val title: String?,
    val host: String?,
    val waiting: Boolean,
    val kind: String? = null,
    val steps: Steps? = null,
  )
  /** MC-570: where a task's plan stands: the step in progress (1-based) of how many. Null when it has no plan. */
  data class Steps(val step: Int, val total: Int)
  data class Quota(
    val label: String,
    val period: String,
    val usedPercent: Double,
    val measuredAt: Long,
    val resetsAt: Long?,
  ) {
    val staleAt: Long get() = measuredAt + STALE_AFTER
    /** MC-432: once its reset time passes, the old percentage no longer holds; the widget says it was reset instead. */
    fun reset(now: Long) = resetsAt != null && now >= resetsAt
  }

  /** The computer's calendar, or the phone's when the zone is unknown. */
  private val hostZone: TimeZone = zone(timeZone) ?: TimeZone.getDefault()

  private val dayEnd: Long = todayUntil ?: startOfNextDay(updatedAt, hostZone)

  fun stale(now: Long) = now >= updatedAt + STALE_AFTER
  /** The task list only while it is recent: an old list would show finished work as still running. The counts stay. */
  fun showTasks(now: Long) = connected > 0 && updatedAt > 0 && now + 60_000 >= updatedAt && now < updatedAt + HIDE_AFTER
  // MC-432: the app refreshes the widget only while it is open, so the last values stay, labelled with their day and age.
  fun showTokens() = connected > 0 && tokens != null
  fun showCost() = connected > 0 && cost != null

  /** How many midnights (the computer's day) have passed since the snapshot: 0 today, 1 yesterday, at most [WEEK_DAYS] + 1. */
  fun daysBehind(now: Long): Int {
    var end = dayEnd
    var days = 0
    while (now >= end && days <= WEEK_DAYS) {
      days++
      end = startOfNextDay(end, hostZone)
    }
    return days
  }

  fun nextChange(now: Long): Long? {
    // With no computer online the numbers are hidden, but the header still shows the snapshot's age; keep it moving.
    if (connected == 0) {
      return listOfNotNull(updatedAt + STALE_AFTER, ageStep(updatedAt, now), startOfNextDay(now)).filter { it > now }.minOrNull()
    }
    val times = mutableListOf(updatedAt + STALE_AFTER, updatedAt + HIDE_AFTER, ageStep(updatedAt, now), startOfNextDay(now))
    var end = dayEnd
    repeat(WEEK_DAYS + 1) {
      times.add(end)
      end = startOfNextDay(end, hostZone)
    }
    for (quota in quotas) {
      times.add(quota.staleAt)
      times.add(ageStep(quota.measuredAt, now))
      quota.resetsAt?.let(times::add)
    }
    return times.filterNotNull().filter { it > now }.minOrNull()
  }

  // Construct a fresh object. The argument from JS may contain extra keys that must never be persisted.
  fun encode(): String = JSONObject()
    .put("version", 1).put("updatedAt", updatedAt).put("connected", connected).put("totalHosts", totalHosts)
    .put("active", active).put("needsAttention", needsAttention).put("tokens", tokens).put("todayUntil", todayUntil)
    .put("cost", cost).put("week", week?.let { JSONArray(it) })
    .put("modelCount", modelCount).put("quotaState", quotaState)
    .put("models", JSONArray(models.map { JSONObject().put("label", it.label).put("tokens", it.tokens).put("cost", it.cost) }))
    .put("quotas", JSONArray(quotas.map {
      JSONObject().put("label", it.label).put("period", it.period).put("usedPercent", it.usedPercent)
        .put("measuredAt", it.measuredAt).put("resetsAt", it.resetsAt)
    }))
    .put("tasks", JSONArray(tasks.map {
      JSONObject().put("key", it.key).put("title", it.title).put("host", it.host).put("waiting", it.waiting).put("kind", it.kind)
        .put("step", it.steps?.step).put("total", it.steps?.total)
    })).put("timeZone", timeZone).toString()

  companion object {
    const val MAX_BYTES = 16_384
    const val MAX_TASKS = 5
    private const val MAX_STEPS = 9_999L
    private val KINDS = setOf("session", "bot", "loop")
    const val STALE_AFTER = 15 * 60_000L
    const val HIDE_AFTER = 60 * 60_000L
    const val WEEK_DAYS = 7
    private const val AGE_STEP = 5 * 60_000L

    /**
     * MC-434: the first moment of the day after [at]'s day in [zone]. Midnight, or the first valid time where a zone moves
     * its clock forward at midnight (Chile, Egypt); a day is 23 or 25 hours around a daylight saving change. Adding a day
     * to the last day end instead drifts by an hour after such a day, and in another zone than the computer's.
     */
    fun startOfNextDay(at: Long, zone: TimeZone = TimeZone.getDefault()): Long = Calendar.getInstance(zone).apply {
      timeInMillis = at
      add(Calendar.DAY_OF_MONTH, 1)
      set(Calendar.HOUR_OF_DAY, 0)
      set(Calendar.MINUTE, 0)
      set(Calendar.SECOND, 0)
      set(Calendar.MILLISECOND, 0)
    }.timeInMillis

    private val offsetZone = Regex("""UTC([+-]\d{2}:\d{2})""")
    private val zoneName = Regex("""[A-Za-z0-9_+/:-]{1,80}""")

    /** The computer's zone, from its IANA name or the "UTC+09:00" it sends without one; null when this phone lacks it. */
    fun zone(name: String?): TimeZone? {
      if (name == null) return null
      offsetZone.matchEntire(name)?.let { return TimeZone.getTimeZone("GMT" + it.groupValues[1]) }
      val zone = TimeZone.getTimeZone(name)
      // An unknown name reads as GMT.
      return zone.takeIf { it.id == name }
    }

    fun startOfDay(at: Long) = Calendar.getInstance().apply {
      timeInMillis = at
      set(Calendar.HOUR_OF_DAY, 0)
      set(Calendar.MINUTE, 0)
      set(Calendar.SECOND, 0)
      set(Calendar.MILLISECOND, 0)
    }.timeInMillis

    /**
     * When an age label measured from [from] next changes: it starts at [STALE_AFTER], then moves every five minutes in the
     * first hour and every hour for the rest of that day. Day changes come from the midnights in [nextChange].
     */
    fun ageStep(from: Long, now: Long): Long? {
      val age = now - from
      return when {
        age < STALE_AFTER -> from + STALE_AFTER
        age < HIDE_AFTER -> from + (age / AGE_STEP + 1) * AGE_STEP
        startOfDay(from) == startOfDay(now) -> from + (age / HIDE_AFTER + 1) * HIDE_AFTER
        else -> null
      }
    }
    private const val MAX_TIMESTAMP = 253_402_300_799_999L
    private val taskKey = Regex("[A-Za-z0-9_-]{8,100}")
    private val unsafe = Regex("""[/\\@:=\x00-\x1f\x7f\u202a-\u202e\u2066-\u2069]""")

    private fun JSONObject.number(key: String, limit: Long = Long.MAX_VALUE): Long {
      val raw = get(key)
      require(raw is Int || raw is Long)
      return (raw as Number).toLong().also { require(it in 0..limit) }
    }

    private fun JSONObject.count(key: String) = number(key, 1_000_000).toInt()

    /** A cost in USD: finite, not negative and below a billion. A missing or null key is no cost. */
    private fun usd(raw: Any?): Double? {
      if (raw == null || raw == JSONObject.NULL) return null
      require(raw is Number)
      return raw.toDouble().also { require(it.isFinite() && it >= 0.0 && it < 1e9) }
    }
    private fun JSONObject.usd(key: String): Double? = usd(opt(key))
    private fun JSONObject.label(key: String, limit: Int = 64): String? {
      if (isNull(key)) return null
      val value = get(key) as String
      require(value.isNotEmpty() && value.length <= limit && !unsafe.containsMatchIn(value))
      return value
    }

    private fun <T> JSONObject.rows(key: String, max: Int, read: JSONObject.() -> T): List<T> {
      val items = getJSONArray(key)
      require(items.length() <= max)
      return List(items.length()) { read(items.getJSONObject(it)) }
    }

    fun decode(json: String): HomeSnapshot? = try {
      require(json.length <= MAX_BYTES && json.toByteArray().size <= MAX_BYTES)
      val obj = JSONObject(json)
      with(obj) {
        require(number("version") == 1L)
        val total = count("totalHosts")
        val connected = count("connected").also { require(it <= total) }
        val active = count("active")
        val needsAttention = count("needsAttention").also { require(it <= active) }
        val tokens = if (isNull("tokens")) null else number("tokens")
        val state = get("quotaState") as String
        require(state in listOf("shared", "private", "unavailable", "expired"))
        val models = rows("models", 2) { Model(requireNotNull(label("label")), number("tokens"), usd("cost")) }
        val cost = usd("cost")
        val week = optJSONArray("week")?.let { days ->
          require(days.length() == 7)
          List(7) { requireNotNull(usd(days.get(it))) }
        }
        require(opt("week") == null || isNull("week") || week != null)
        val quotas = rows("quotas", 2) {
          require(state == "shared")
          Quota(
            requireNotNull(label("label")), requireNotNull(label("period", 24)),
            (get("usedPercent") as Number).toDouble().also { require(it in 0.0..100.0) },
            number("measuredAt", MAX_TIMESTAMP),
            if (isNull("resetsAt")) null else number("resetsAt", MAX_TIMESTAMP),
          )
        }
        val tasks = rows("tasks", minOf(MAX_TASKS, active)) {
          val key = get("key") as String
          require(taskKey.matches(key))
          val kind = if (has("kind") && !isNull("kind")) (get("kind") as String).also { require(it in KINDS) } else null
          val steps = if (has("step") || has("total")) {
            val of = number("total", MAX_STEPS).toInt()
            Steps(number("step", MAX_STEPS).toInt().also { require(it in 1..of) }, of)
          } else null
          TaskRow(key, label("title"), label("host"), get("waiting") as Boolean, kind, steps)
        }
        require(connected > 0 || (models.isEmpty() && quotas.isEmpty() && tasks.isEmpty() && tokens == null && cost == null))
        val zone = if (has("timeZone") && !isNull("timeZone")) (get("timeZone") as String).also { require(zoneName.matches(it)) } else null
        HomeSnapshot(
          number("updatedAt", MAX_TIMESTAMP), connected, total, active, needsAttention, tokens, cost, week,
          if (isNull("todayUntil")) null else number("todayUntil", MAX_TIMESTAMP),
          count("modelCount"), models, quotas, state, tasks, zone,
        )
      }
    } catch (_: Exception) {
      null
    }
  }
}
