import Foundation

/// MC-418. This is the entire bridge between the app and its home screen widget.
/// Keep it separate from Live Activities, their keychain group and their actions.
struct MightyHomeSnapshot: Codable {
  static let kind = "MightyCodeGlance"
  static let staleAfter: Int64 = 15 * 60_000
  static let hideAfter: Int64 = 60 * 60_000
  static let weekDays = 7
  private static let ageStep: Int64 = 5 * 60_000
  static let maximumBytes = 16_384

  struct Model: Codable {
    let label: String
    let tokens: Int64
    /// MC-431: today's cost in USD. Absent when any computer does not send costs.
    let cost: Double?
  }

  struct Quota: Codable {
    let label: String
    let period: String
    let usedPercent: Double
    let measuredAt: Int64
    let resetsAt: Int64?

    var staleAt: Int64 { measuredAt + staleAfter }
    /// MC-432: once its reset time passes, the old percentage no longer holds; the widget says it was reset instead.
    func reset(at now: Int64) -> Bool { resetsAt.map { now >= $0 } ?? false }
  }

  enum QuotaState: String, Codable {
    case shared, unavailable, expired, `private`
  }

  struct TaskRow: Codable {
    let key: String
    let title: String?
    let host: String?
    let waiting: Bool
    /// MC-430: session, bot or loop. Names a row whose title is hidden; older snapshots have none.
    let kind: String?
    /// MC-570: the task's place in its plan, the step it is on (from 1) of how many. Both or neither.
    let step: Int?
    let total: Int?

    var steps: (step: Int, total: Int)? {
      guard let step, let total else { return nil }
      return (step, total)
    }
    fileprivate var validSteps: Bool {
      guard let step, let total else { return step == nil && total == nil }
      return total <= 9_999 && step >= 1 && step <= total
    }
  }

  let version: Int
  let updatedAt: Int64
  let connected: Int
  let totalHosts: Int
  let active: Int
  let needsAttention: Int
  let tokens: Int64?
  /// MC-431: today's cost and the last seven days' cost in USD, oldest first. Both null when a computer has no costs.
  let cost: Double?
  let week: [Double]?
  let todayUntil: Int64?
  let modelCount: Int
  let models: [Model]
  let quotas: [Quota]
  let quotaState: QuotaState
  let tasks: [TaskRow]
  /**
   * MC-434: the computer's time zone (an IANA name, or "UTC+09:00" when it has none), so its later midnights are counted
   * in its own calendar. Absent from an older app, which counts them in the phone's.
   */
  let timeZone: String?

  private static func label(_ text: String, limit: Int = 64) -> Bool {
    !text.isEmpty && text.utf16.count <= limit
      && text.range(of: #"[/\\@:=\x00-\x1f\x7f\u202a-\u202e\u2066-\u2069]"#, options: .regularExpression) == nil
  }

  private static func usd(_ value: Double?) -> Bool {
    value.map { $0.isFinite && $0 >= 0 && $0 < 1e9 } ?? true
  }

  /// Only decode, validate and re-encode this allowlist. Never persist the original JS dictionary.
  static func decode(_ data: Data) -> Self? {
    guard data.count <= maximumBytes, let value = try? JSONDecoder().decode(Self.self, from: data) else { return nil }
    let timestamp: ClosedRange<Int64> = 0...253_402_300_799_999
    guard value.version == 1, timestamp.contains(value.updatedAt),
      (0...1_000_000).contains(value.totalHosts), (0...value.totalHosts).contains(value.connected),
      (0...1_000_000).contains(value.active), (0...value.active).contains(value.needsAttention),
      (0...1_000_000).contains(value.modelCount), (value.tokens ?? 0) >= 0,
      timestamp.contains(value.todayUntil ?? 0),
      value.models.count <= 2, value.quotas.count <= 2, value.tasks.count <= min(5, value.active),
      value.models.allSatisfy({ label($0.label) && $0.tokens >= 0 && usd($0.cost) }),
      usd(value.cost), value.week.map({ $0.count == 7 && $0.allSatisfy { usd($0) } }) ?? true,
      value.quotas.isEmpty || value.quotaState == .shared,
      value.quotas.allSatisfy({
        label($0.label) && label($0.period, limit: 24) && (0...100).contains($0.usedPercent)
          && timestamp.contains($0.measuredAt) && timestamp.contains($0.resetsAt ?? 0)
      }),
      value.tasks.allSatisfy({
        $0.key.range(of: #"^[A-Za-z0-9_-]{8,100}\z"#, options: .regularExpression) != nil
          && ($0.title.map { label($0) } ?? true) && ($0.host.map { label($0) } ?? true)
          && ($0.kind.map { ["session", "bot", "loop"].contains($0) } ?? true)
          && $0.validSteps
      }),
      value.timeZone.map({ $0.range(of: #"^[A-Za-z0-9_+/:-]{1,80}\z"#, options: .regularExpression) != nil }) ?? true,
      value.connected > 0 || (value.models.isEmpty && value.quotas.isEmpty && value.tasks.isEmpty && value.tokens == nil && value.cost == nil)
    else { return nil }
    return value
  }

  var date: Date { Date(timeIntervalSince1970: Double(updatedAt) / 1_000) }

  /** The computer's zone, from its IANA name or the "UTC+09:00" it sends without one; nil when this phone lacks it. */
  static func zone(_ name: String?) -> TimeZone? {
    guard let name else { return nil }
    let parts = name.split(separator: ":")
    if name.count == 9, name.hasPrefix("UTC"), let sign = ["+": 1, "-": -1][String(name.dropFirst(3).prefix(1))],
      parts.count == 2, let hours = Int(parts[0].dropFirst(4)), let minutes = Int(parts[1]) {
      return TimeZone(secondsFromGMT: sign * (hours * 3_600 + minutes * 60))
    }
    return TimeZone(identifier: name)
  }

  /** The computer's calendar, or the phone's when its zone is unknown. */
  private var hostCalendar: Calendar {
    var calendar = Calendar.current
    if let zone = Self.zone(timeZone) { calendar.timeZone = zone }
    return calendar
  }

  var dayEnd: Int64 { todayUntil ?? Self.startOfNextDay(updatedAt, in: hostCalendar) }

  static func millis(_ date: Date) -> Int64 { Int64((date.timeIntervalSince1970 * 1_000).rounded()) }
  static func date(_ at: Int64) -> Date { Date(timeIntervalSince1970: Double(at) / 1_000) }
  static func startOfDay(_ at: Int64) -> Int64 { millis(Calendar.current.startOfDay(for: date(at))) }

  /**
   * MC-434: the first moment of the day after `at`'s day: midnight, or the first valid time where a zone moves its clock
   * forward at midnight (Chile, Egypt); a day is 23 or 25 hours around a daylight saving change. Adding a day to the last
   * day end instead drifts by an hour after such a day, and in another zone than the computer's.
   */
  static func startOfNextDay(_ at: Int64, in calendar: Calendar = .current) -> Int64 {
    let next = calendar.date(byAdding: .day, value: 1, to: date(at)) ?? date(at + 86_400_000)
    return millis(calendar.startOfDay(for: next))
  }

  /**
   * MC-432: the moments an age label measured from `from` changes after `now`: at `staleAfter`, every five minutes in the
   * first hour, then every hour until that day ends. The day changes come from the midnights in `changes(after:)`.
   */
  static func ageSteps(from: Int64, after now: Int64) -> [Int64] {
    var times = [from + staleAfter]
    var at = from + staleAfter + ageStep
    while at <= from + hideAfter {
      times.append(at)
      at += ageStep
    }
    let dayEnd = startOfNextDay(from)
    at = from + 2 * hideAfter
    while at < dayEnd {
      times.append(at)
      at += hideAfter
    }
    return times.filter { $0 > now }
  }

  /// The system can render these changes without a background task or another connection.
  func changes(after now: Int64) -> [Int64] {
    // With no computer online the numbers are hidden, but the header still shows the snapshot's age; keep it moving.
    guard connected > 0 else {
      let times = [updatedAt + Self.staleAfter, Self.startOfNextDay(now)] + Self.ageSteps(from: updatedAt, after: now)
      return Set(times.filter { $0 > now }).sorted()
    }
    var times = [updatedAt + Self.staleAfter, updatedAt + Self.hideAfter] + Self.ageSteps(from: updatedAt, after: now)
    let host = hostCalendar
    var end = dayEnd
    var midnight = Self.startOfNextDay(now)
    for _ in 0...Self.weekDays {
      times += [end, midnight]
      end = Self.startOfNextDay(end, in: host)
      midnight = Self.startOfNextDay(midnight)
    }
    for quota in quotas {
      times += [quota.staleAt] + Self.ageSteps(from: quota.measuredAt, after: now)
      if let reset = quota.resetsAt { times.append(reset) }
    }
    return Set(times.filter { $0 > now }).sorted()
  }

  func stale(at now: Int64) -> Bool { now >= updatedAt + Self.staleAfter }
  /// The task list only while it is recent: an old list would show finished work as still running. The counts stay.
  func showTasks(at now: Int64) -> Bool {
    connected > 0 && updatedAt > 0 && now + 60_000 >= updatedAt && now < updatedAt + Self.hideAfter
  }
  // MC-432: the app refreshes the widget only while it is open, so the last values stay, labelled with their day and age.
  var showTokens: Bool { connected > 0 && tokens != nil }
  var showCost: Bool { connected > 0 && cost != nil }

  /// How many midnights (the computer's day) have passed since the snapshot: 0 today, 1 yesterday, at most `weekDays` + 1.
  func daysBehind(at now: Int64) -> Int {
    let host = hostCalendar
    var end = dayEnd
    var days = 0
    while now >= end && days <= Self.weekDays {
      days += 1
      end = Self.startOfNextDay(end, in: host)
    }
    return days
  }
}

#if os(iOS)
enum MightyHomeStore {
  private static var location: URL? {
    guard let group = Bundle.main.object(forInfoDictionaryKey: "MightyGlanceAppGroup") as? String,
      let root = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)
    else { return nil }
    return root.appendingPathComponent("Library/Caches/mighty-glance-v1.json")
  }

  static func load() -> MightyHomeSnapshot? {
    guard let url = location, let data = try? Data(contentsOf: url) else { return nil }
    return MightyHomeSnapshot.decode(data)
  }

  /// Called on Expo's serial async queue. Explicit clear, invalid data and failed replacement must not retain old names.
  static func write(_ json: String?) -> Bool {
    guard let url = location else { return false }
    let files = FileManager.default
    do {
      if let json, let snapshot = MightyHomeSnapshot.decode(Data(json.utf8)) {
        try files.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try JSONEncoder().encode(snapshot).write(to: url, options: [.atomic, .completeFileProtection])
        return true
      }
      do {
        try files.removeItem(at: url)
      } catch CocoaError.fileNoSuchFile {
        // Already cleared.
      }
      return json == nil
    } catch {
      try? files.removeItem(at: url)
      return false
    }
  }
}
#endif
