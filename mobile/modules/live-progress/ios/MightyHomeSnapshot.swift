import Foundation

/// MC-418. This is the entire bridge between the app and its home screen widget.
/// Keep it separate from Live Activities, their keychain group and their actions.
struct MightyHomeSnapshot: Codable {
  static let kind = "MightyCodeGlance"
  static let staleAfter: Int64 = 15 * 60_000
  static let hideAfter: Int64 = 60 * 60_000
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
    var expiry: Int64 { min(resetsAt ?? Int64.max, measuredAt + hideAfter) }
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
      }),
      value.connected > 0 || (value.models.isEmpty && value.quotas.isEmpty && value.tasks.isEmpty && value.tokens == nil && value.cost == nil)
    else { return nil }
    return value
  }

  var date: Date { Date(timeIntervalSince1970: Double(updatedAt) / 1_000) }
  var dayEnd: Int64 {
    if let until = todayUntil { return until }
    let end = Calendar.current.dateInterval(of: .day, for: date)?.end ?? date
    return Int64(end.timeIntervalSince1970 * 1_000)
  }

  /// The system can render these changes without a background task or another connection.
  func changes(after now: Int64) -> [Int64] {
    guard connected > 0 else { return [] }
    var times = [updatedAt + Self.staleAfter, updatedAt + Self.hideAfter]
    if tokens != nil || cost != nil { times.append(dayEnd) }
    for quota in quotas {
      if quota.staleAt < quota.expiry { times.append(quota.staleAt) }
      times.append(quota.expiry)
    }
    return Set(times.filter { $0 > now }).sorted()
  }

  func stale(at now: Int64) -> Bool { now >= updatedAt + Self.staleAfter }
  func showTasks(at now: Int64) -> Bool {
    connected > 0 && updatedAt > 0 && now + 60_000 >= updatedAt && now < updatedAt + Self.hideAfter
  }
  func showTokens(at now: Int64) -> Bool { connected > 0 && now < dayEnd && tokens != nil }
  func showCost(at now: Int64) -> Bool { connected > 0 && now < dayEnd && cost != nil }
  func visibleQuotas(at now: Int64) -> [Quota] { quotas.filter { $0.expiry > now } }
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
