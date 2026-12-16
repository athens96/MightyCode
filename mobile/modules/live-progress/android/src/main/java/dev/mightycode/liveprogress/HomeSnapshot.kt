package dev.mightycode.liveprogress

import java.util.Calendar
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
) {
  data class Model(val label: String, val tokens: Long, val cost: Double? = null)
  /** MC-430: `kind` (session, bot or loop) names a row whose title is hidden; it says nothing about the task itself. */
  data class TaskRow(val key: String, val title: String?, val host: String?, val waiting: Boolean, val kind: String? = null)
  data class Quota(
    val label: String,
    val period: String,
    val usedPercent: Double,
    val measuredAt: Long,
    val resetsAt: Long?,
  ) {
    val staleAt: Long get() = measuredAt + STALE_AFTER
    val expiry: Long get() = minOf(resetsAt ?: Long.MAX_VALUE, measuredAt + HIDE_AFTER)
  }

  private val dayEnd: Long = todayUntil ?: Calendar.getInstance().apply {
    timeInMillis = updatedAt
    add(Calendar.DAY_OF_MONTH, 1)
    set(Calendar.HOUR_OF_DAY, 0)
    set(Calendar.MINUTE, 0)
    set(Calendar.SECOND, 0)
    set(Calendar.MILLISECOND, 0)
  }.timeInMillis

  fun stale(now: Long) = now >= updatedAt + STALE_AFTER
  fun showTasks(now: Long) = connected > 0 && updatedAt > 0 && now + 60_000 >= updatedAt && now < updatedAt + HIDE_AFTER
  fun showTokens(now: Long) = connected > 0 && now < dayEnd && tokens != null
  fun showCost(now: Long) = connected > 0 && now < dayEnd && cost != null
  fun visibleQuotas(now: Long) = quotas.filter { it.expiry > now }

  fun nextChange(now: Long): Long? {
    if (connected == 0) return null
    val times = mutableListOf(updatedAt + STALE_AFTER, updatedAt + HIDE_AFTER)
    if (tokens != null || cost != null) times.add(dayEnd)
    for (quota in quotas) {
      if (quota.staleAt < quota.expiry) times.add(quota.staleAt)
      times.add(quota.expiry)
    }
    return times.filter { it > now }.minOrNull()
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
    })).toString()

  companion object {
    const val MAX_BYTES = 16_384
    const val MAX_TASKS = 5
    private val KINDS = setOf("session", "bot", "loop")
    const val STALE_AFTER = 15 * 60_000L
    const val HIDE_AFTER = 60 * 60_000L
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
          TaskRow(key, label("title"), label("host"), get("waiting") as Boolean, kind)
        }
        require(connected > 0 || (models.isEmpty() && quotas.isEmpty() && tasks.isEmpty() && tokens == null && cost == null))
        HomeSnapshot(
          number("updatedAt", MAX_TIMESTAMP), connected, total, active, needsAttention, tokens, cost, week,
          if (isNull("todayUntil")) null else number("todayUntil", MAX_TIMESTAMP),
          count("modelCount"), models, quotas, state, tasks,
        )
      }
    } catch (_: Exception) {
      null
    }
  }
}
