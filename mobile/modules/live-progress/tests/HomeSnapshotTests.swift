import Foundation

/// Run with tests/check-home-widget.sh. Both platforms read the same JS payload.
@main
struct HomeSnapshotTests {
  static func main() throws {
    typealias Snapshot = MightyHomeSnapshot
    let bytes = try Data(contentsOf: URL(fileURLWithPath: CommandLine.arguments[1]))
    let fixture = try JSONSerialization.jsonObject(with: bytes) as! [String: Any]
    func decode(_ overrides: [String: Any]) -> Snapshot? {
      let changed = fixture.merging(overrides) { _, replacement in replacement }
      return Snapshot.decode(try! JSONSerialization.data(withJSONObject: changed))
    }

    let snapshot = Snapshot.decode(bytes)!
    let now = snapshot.updatedAt
    precondition(snapshot.tokens == 128_000 && snapshot.models.count == 2 && snapshot.modelCount == 3)
    precondition(snapshot.connected == 2 && snapshot.active == 5 && snapshot.needsAttention == 1)
    precondition(snapshot.tasks.count == 5 && snapshot.tasks[1].kind == "bot" && snapshot.tasks[0].title == nil && snapshot.tasks[0].waiting)
    let written = try JSONEncoder().encode(snapshot)
    let encoded = String(decoding: written, as: UTF8.self)
    precondition(!encoded.contains("unshared-extra") && !encoded.contains("not-for-the-widget"))
    precondition(Snapshot.decode(written)?.tokens == snapshot.tokens)
    // MC-431: cost first, per model, and the last seven days.
    precondition(snapshot.cost == 25.68 && snapshot.week?.count == 7 && snapshot.week?.last == 25.68)
    precondition(snapshot.models[0].cost == 23.5 && Snapshot.decode(written)?.week == snapshot.week)
    precondition(snapshot.showCost(at: now + 7_199_999) && !snapshot.showCost(at: now + 7_200_000))
    let older = decode(["cost": NSNull(), "week": NSNull()])!
    precondition(older.cost == nil && older.week == nil && older.tokens == 128_000)

    // The account measurement predates the last task update. One limit resets before the hour.
    let expected: [Int64] = [600_000, 900_000, 1_800_000, 3_600_000, 7_200_000]
    precondition(snapshot.changes(after: now) == expected.map { $0 + now })
    precondition(snapshot.quotas[0].staleAt == now + 600_000)
    precondition(!snapshot.stale(at: now + 899_999) && snapshot.stale(at: now + 900_000))
    precondition(snapshot.showTasks(at: now + 3_599_999) && !snapshot.showTasks(at: now + 3_600_000))
    precondition(snapshot.showTokens(at: now + 7_199_999) && !snapshot.showTokens(at: now + 7_200_000))
    precondition(snapshot.visibleQuotas(at: now + 1_799_999).count == 2)
    precondition(snapshot.visibleQuotas(at: now + 1_800_000).count == 1)
    precondition(snapshot.visibleQuotas(at: now + 3_600_000).isEmpty)

    let invalid: [[String: Any]] = [
      ["version": 2], ["active": -1], ["active": 0], ["needsAttention": 6], ["tokens": -1],
      ["connected": 3], ["connected": 0], ["quotaState": "private"],
      ["cost": -1], ["cost": "1"], ["week": [1, 2]], ["week": "x"],
      ["models": Array(repeating: ["label": "Model", "tokens": 1], count: 3)],
      ["quotas": [["label": "App", "period": "7d", "usedPercent": 101, "measuredAt": now]]],
      ["tasks": [["key": "../../private", "waiting": false]]],
      ["tasks": [["key": "opaque-key", "title": "/private/file", "waiting": true]]],
    ]
    for item in invalid { precondition(decode(item) == nil) }
    precondition(Snapshot.decode(Data(repeating: 32, count: 16_385)) == nil)
    var empty: [String: Any] = [
      "active": 0, "tasks": [], "needsAttention": 0, "tokens": 0,
      "modelCount": 0, "models": [], "quotas": [], "quotaState": "private",
    ]
    let idle = decode(empty)!
    precondition(idle.showTasks(at: now) && idle.active == 0 && idle.tokens == 0 && idle.quotaState == .private)
    empty["connected"] = 0
    empty["tokens"] = NSNull()
    empty["cost"] = NSNull()
    empty["week"] = NSNull()
    let offline = decode(empty)!
    precondition(!offline.showTasks(at: now) && !offline.showTokens(at: now) && offline.changes(after: now).isEmpty)
    print("Swift home widget snapshot checks passed.")
  }
}
