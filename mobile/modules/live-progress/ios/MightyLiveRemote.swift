import CryptoKit
import Foundation
import Security

// MC-287: the Live Activity while the app is closed. A paired computer sends its board of tasks through the relay to APNs as a
// Live Activity update; the relay, FCM and APNs see only `sealed`, the board sealed under the phone's push key for that pairing
// (native/tauri/crates/mighty-remote/src/push/live_activity.rs). This file opens it and writes the activity's state from it, with
// the other computers' tasks the app or an earlier update put there. It is compiled twice, like MightyLiveActivityAttributes.swift:
// into the module (which keeps the keys, and reads the state back for JS) and into the widget extension (which draws it);
// plugins/with-ios-live-activity.js copies it there.
//
// What the two share lives in a keychain group both are entitled to (Info.plist `MightyLiveKeychainGroup`), readable after the
// first unlock (the lock screen draws the activity), never synced or backed up:
// - `config`: each pairing's push key and handle, and the words in the app's language (live-activity.ts `setLiveActivityRemote`);
// - `board`: the state the app last drew, and when;
// - `remote`: each computer's board from the last update it sent, and when it came.
public enum MightyLiveRemote {
  public typealias Attributes = MightyLiveActivityAttributes
  public typealias LiveTask = MightyLiveActivityAttributes.LiveTask

  /// The envelope's format byte and the AAD's prefix (the host's `seal_live`).
  static let version: UInt8 = 1
  static let aadPrefix = "mighty-live-v1:"
  static let service = "dev.mightycode.live"
  /// A computer's board is kept this long: an activity lasts at most 12 hours.
  static let keepMs: Double = 12 * 60 * 60 * 1000

  // MARK: What the app hands over

  struct Key: Codable {
    var storageId: String
    var handle: String
    /// The 32-byte push key, base64.
    var key: String
  }

  struct Texts: Codable {
    var phases: [String: String]
    var progress: String
    var tasks: String
    var attention: String
    var more: String
    var rowsMore: String
    /// The board's header (MC-569); an older app's words have none.
    var boardWaiting: String?
    var boardRunning: String?
    var boardDone: String?
    var boardFailed: String?
    var buttons: [String: [Attributes.Action]]
  }

  struct Config: Codable {
    var keys: [Key]
    var texts: Texts
    var board: Bool?
  }

  // MARK: What a computer sends (`task_json` in live_activity.rs)

  struct RemoteRow: Codable {
    var label: String
    var state: String
  }

  struct RemoteRequest: Codable {
    var requestId: String
    var runId: String
    var buttons: String
    /// `choices` only: the names of the question's first choices (MC-569).
    var opts: [String]?
  }

  struct RemoteTask: Codable {
    var s: String
    var title: String
    var host: String
    var phase: String
    var pct: Int
    var i: Int
    var n: Int
    var seg: String
    var step: String
    var next: String?
    var line: String
    var start: Double
    var result: String?
    var rows: [RemoteRow]?
    var more: Int?
    var req: RemoteRequest?
  }

  struct RemoteBoard: Codable {
    var v: Int
    var tasks: [RemoteTask]
    var more: Int
  }

  // MARK: What is kept between updates

  struct AppBoard: Codable {
    /// Epoch ms of the app's last draw.
    var at: Double
    var state: Attributes.ContentState
  }

  struct HostBoard: Codable {
    /// The envelope it came in: drawing the same update again keeps `receivedAt`.
    var sealed: String
    var receivedAt: Double
    var tasks: [LiveTask]
    var more: Int
  }

  // MARK: The shared keychain group

  /// `$(AppIdentifierPrefix)<app bundle id>.live`, as the build wrote it; nil in a build without it (nothing is shared then).
  static var group: String? {
    guard let group = Bundle.main.object(forInfoDictionaryKey: "MightyLiveKeychainGroup") as? String,
      !group.isEmpty, !group.contains("$(")
    else { return nil }
    return group
  }

  private static func query(_ account: String, _ group: String) -> [String: Any] {
    [
      kSecClass as String: kSecClassGenericPassword,
      kSecAttrService as String: service,
      kSecAttrAccount as String: account,
      kSecAttrAccessGroup as String: group,
    ]
  }

  static func read(_ account: String) -> Data? {
    guard let group else { return nil }
    var q = query(account, group)
    q[kSecReturnData as String] = true
    q[kSecMatchLimit as String] = kSecMatchLimitOne
    var item: CFTypeRef?
    guard SecItemCopyMatching(q as CFDictionary, &item) == errSecSuccess else { return nil }
    return item as? Data
  }

  /// Writes (nil: deletes) one item; false when the build has no shared group or the keychain refused.
  @discardableResult
  static func write(_ account: String, _ data: Data?) -> Bool {
    guard let group else { return false }
    let q = query(account, group)
    guard let data else {
      let status = SecItemDelete(q as CFDictionary)
      return status == errSecSuccess || status == errSecItemNotFound
    }
    let attributes: [String: Any] = [
      kSecValueData as String: data,
      kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
    ]
    let status = SecItemUpdate(q as CFDictionary, attributes as CFDictionary)
    if status == errSecItemNotFound {
      return SecItemAdd(q.merging(attributes) { $1 } as CFDictionary, nil) == errSecSuccess
    }
    return status == errSecSuccess
  }

  private static func load<T: Decodable>(_ type: T.Type, _ account: String) -> T? {
    read(account).flatMap { try? JSONDecoder().decode(type, from: $0) }
  }

  private static func save<T: Encodable>(_ value: T, _ account: String) {
    if let data = try? JSONEncoder().encode(value) { write(account, data) }
  }

  // MARK: The app's side

  /// The keys and words from JS; false when they do not decode or cannot be kept.
  public static func setConfig(_ json: String) -> Bool {
    guard let data = json.data(using: .utf8), (try? JSONDecoder().decode(Config.self, from: data)) != nil else { return false }
    return write("config", data)
  }

  /// The state the app drew now: a computer's board that came before it gives way to it.
  public static func rememberAppBoard(_ state: Attributes.ContentState) {
    guard state.sealed == nil else { return }
    save(AppBoard(at: Date().timeIntervalSince1970 * 1000, state: state), "board")
  }

  /// A new activity, or none: nothing of the last one's boards is drawn again.
  public static func forgetBoards() {
    write("board", nil)
    write("remote", nil)
  }

  static func now() -> Double {
    Date().timeIntervalSince1970 * 1000
  }

  // MARK: Opening a computer's board

  static func bytes(base64url: String) -> Data? {
    var text = base64url.replacingOccurrences(of: "-", with: "+").replacingOccurrences(of: "_", with: "/")
    while text.count % 4 != 0 { text += "=" }
    return Data(base64Encoded: text)
  }

  /// The pairing whose key opens the envelope, and the board in it.
  static func open(_ sealed: String, keys: [Key]) -> (Key, RemoteBoard)? {
    guard let envelope = bytes(base64url: sealed), envelope.count > 1 + 12 + 16, envelope.first == version,
      let box = try? ChaChaPoly.SealedBox(combined: envelope.dropFirst())
    else { return nil }
    for key in keys {
      guard let raw = Data(base64Encoded: key.key), raw.count == 32 else { continue }
      let aad = Data((aadPrefix + key.handle).utf8)
      guard let plain = try? ChaChaPoly.open(box, using: SymmetricKey(data: raw), authenticating: aad) else { continue }
      guard let board = try? JSONDecoder().decode(RemoteBoard.self, from: plain) else { return nil }
      return (key, board)
    }
    return nil
  }

  /// `encodeURIComponent`, as the app writes its links.
  static func component(_ text: String) -> String {
    let allowed = CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "-_.!~*'()"))
    return text.addingPercentEncoding(withAllowedCharacters: allowed) ?? text
  }

  static func counted(_ template: String, _ count: Int) -> String {
    template.replacingOccurrences(of: "{count}", with: String(count))
  }

  /// A request's buttons: the app's for a permission, or the question's own first choices.
  static func answers(_ request: RemoteRequest, texts: Texts) -> [Attributes.Action] {
    guard request.buttons == "choices" else { return texts.buttons[request.buttons] ?? [] }
    return (request.opts ?? []).prefix(3).enumerated().map { Attributes.Action(id: "option\($0.offset)", title: $0.element) }
  }

  /// The board's header: "답 필요 1 · 진행 2 · 완료 1". Tasks a computer only counted (`more`) read as running.
  static func boardSummary(_ all: [LiveTask], total: Int, texts: Texts) -> String {
    let waiting = all.filter { tier($0) == 0 }.count
    let failed = all.filter { $0.phase == "failed" }.count
    let done = all.filter { $0.phase == "completed" }.count
    return [
      (texts.boardWaiting, waiting), (texts.boardRunning, total - waiting - failed - done), (texts.boardDone, done),
      (texts.boardFailed, failed),
    ]
    .compactMap { words, count in count > 0 ? words.map { counted($0, count) } : nil }
    .joined(separator: " · ")
  }

  /// One task of a computer's board as the widget draws it (the app's `liveActivityTaskFor`).
  static func task(_ remote: RemoteTask, storageId: String, texts: Texts) -> LiveTask {
    let word = texts.phases[remote.phase] ?? remote.phase
    let stepTitle: String
    switch remote.phase {
    case "completed", "stopped": stepTitle = word
    case "failed": stepTitle = remote.step.isEmpty ? word : "\(word) · \(remote.step)"
    default: stepTitle = remote.step.isEmpty ? word : remote.step
    }
    let waiting = remote.phase == "waiting"
    var actions: [Attributes.Action]?
    var target: Attributes.Target?
    if waiting, let request = remote.req, case let buttons = answers(request, texts: texts), !buttons.isEmpty {
      actions = buttons
      target = Attributes.Target(
        storageId: storageId, sessionId: remote.s, requestId: request.requestId, runId: request.runId, buttons: request.buttons)
    }
    let more = remote.more ?? 0
    return LiveTask(
      id: "live:\(storageId):\(remote.s)",
      title: remote.title,
      hostName: remote.host,
      stepTitle: stepTitle,
      nextTitle: remote.next,
      stepIndex: remote.i,
      stepTotal: remote.n,
      percent: remote.pct,
      phase: remote.phase,
      segments: remote.seg,
      contentLine: remote.line.isEmpty ? texts.progress : remote.line,
      startedAtMs: remote.start,
      resultLine: remote.result,
      waiting: waiting,
      deepLink: "mightycode://host/\(component(storageId))/session/\(component(remote.s))",
      rows: remote.rows?.map { Attributes.Row(label: $0.label, state: $0.state) },
      rowsMore: more > 0 ? counted(texts.rowsMore, more) : nil,
      actions: actions,
      target: target,
      note: nil
    )
  }

  /// The pairing a task of the app's board belongs to (`live:<storageId>:<sessionId>`).
  static func storageId(of task: LiveTask) -> String? {
    guard task.id.hasPrefix("live:") else { return nil }
    let rest = task.id.dropFirst("live:".count)
    guard let colon = rest.firstIndex(of: ":") else { return nil }
    return String(rest[..<colon])
  }

  /// 0 waiting, 1 running, 2 a result (the app's `tier`).
  static func tier(_ task: LiveTask) -> Int {
    if task.waiting && task.note == nil { return 0 }
    if task.phase == "completed" || task.phase == "failed" { return 2 }
    return 1
  }

  // MARK: The state to draw

  /// The state to draw: the state as given when the app drew it; for a computer's update, its board with the other computers'
  /// tasks from the app's last draw or their own later updates; when it cannot be opened, the empty state as it came.
  public static func resolve(_ state: Attributes.ContentState) -> Attributes.ContentState {
    guard let sealed = state.sealed,
      let config = load(Config.self, "config"),
      let opened = open(sealed, keys: config.keys)
    else { return state }
    let (key, board) = opened
    let now = now()
    var hosts = load([String: HostBoard].self, "remote") ?? [:]
    hosts = hosts.filter { now - $0.value.receivedAt < keepMs }
    if hosts[key.storageId]?.sealed != sealed {
      hosts[key.storageId] = HostBoard(
        sealed: sealed, receivedAt: now,
        tasks: board.tasks.map { task($0, storageId: key.storageId, texts: config.texts) }, more: max(0, board.more))
      save(hosts, "remote")
    }
    let app = load(AppBoard.self, "board")
    // A computer's own update counts when it came after the app's last draw.
    let since = app?.at ?? 0
    let fresh = hosts.filter { $0.value.receivedAt >= since }
    var order: [String] = []
    var tasks: [String: [LiveTask]] = [:]
    var more = 0
    var replaced = false
    for task in app?.state.tasks ?? [] {
      guard let id = storageId(of: task) else { continue }
      if !order.contains(id) { order.append(id) }
      if fresh[id] == nil { tasks[id, default: []].append(task) } else { replaced = true }
    }
    for id in fresh.keys.sorted() where !order.contains(id) { order.append(id) }
    for (id, host) in fresh {
      tasks[id] = host.tasks
      more += host.more
    }
    if let app, !replaced { more += app.state.more }
    let all = order.flatMap { tasks[$0] ?? [] }
      .enumerated()
      .sorted { tier($0.element) != tier($1.element) ? tier($0.element) < tier($1.element) : $0.offset < $1.offset }
      .map(\.element)
    let shown = all.prefix(MightyLiveActivityAttributes.maxTasks).enumerated().map { index, task -> LiveTask in
      guard index > 0 else { return task }
      var other = task
      other.rows = nil
      other.rowsMore = nil
      return other
    }
    let total = all.count + more
    let left = total - shown.count
    let attention = all.filter { tier($0) == 0 }.count
    let asBoard = config.board == true && config.texts.boardWaiting != nil
    let summary = asBoard ? [boardSummary(all, total: total, texts: config.texts)] : [counted(config.texts.tasks, total)] + (attention > 0 ? [counted(config.texts.attention, attention)] : [])
    return Attributes.ContentState(
      tasks: Array(shown),
      summary: summary.joined(separator: " · "),
      more: left,
      moreLine: left > 0 ? counted(config.texts.more, left) : "",
      sealed: nil,
      board: asBoard
    )
  }
}
