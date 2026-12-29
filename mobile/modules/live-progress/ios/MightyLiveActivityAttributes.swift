import ActivityKit
import AppIntents
import Foundation

// The phone's one Live Activity (MC-286, MC-307). This file is compiled twice: into this module (which starts, updates and
// ends the activity and runs its buttons) and into the widget extension (which draws it); plugins/with-ios-live-activity.js
// copies it there. ActivityKit and App Intents match the two copies by the types' names, so the names and the fields must
// stay the same in both.
public struct MightyLiveActivityAttributes: ActivityAttributes {
  /// One step row of the first task's list.
  public struct Row: Codable, Hashable, Sendable {
    public var label: String
    /// d done, c current, p pending, f failed.
    public var state: String
  }

  /// An answer button of a waiting task.
  public struct Action: Codable, Hashable, Sendable {
    /// allow, deny, once, always, or a question's choice by its place (option0, option1, option2; MC-569).
    public var id: String
    public var title: String
  }

  /// What a task's buttons act on: the pairing and pane, and the permission request (ids only, never a secret).
  public struct Target: Codable, Hashable, Sendable {
    public var storageId: String
    public var sessionId: String
    public var requestId: String?
    public var runId: String?
    public var buttons: String?
  }

  /// One running task.
  public struct LiveTask: Codable, Hashable, Sendable {
    /// The card's slot (`live:<storageId>:<sessionId>`).
    public var id: String
    /// The task (the request or the loop).
    public var title: String
    /// The computer and workspace ("MacBook Pro · demo").
    public var hostName: String
    /// What the run does now: the current step's name, else what it is doing.
    public var stepTitle: String
    /// The next step's name, when the plan says.
    public var nextTitle: String?
    /// 1-based current step and the plan's step count; 0 when the run has no plan.
    public var stepIndex: Int
    public var stepTotal: Int
    /// 0...100.
    public var percent: Int
    /// The push phase: starting, analyzing, working, verifying, waiting, finishing, completed, failed, stopped.
    public var phase: String
    /// One character per plan step: d done, c current, p pending, f failed. Empty for a plain bar.
    public var segments: String
    /// One line of what is happening (or the question while waiting).
    public var contentLine: String
    /// Epoch ms of the run's start, for the elapsed timer; 0 when unknown.
    public var startedAtMs: Double
    /// The result line of a completed or failed run.
    public var resultLine: String?
    /// The run waits for the user (permission, question, plan).
    public var waiting: Bool
    /// mightycode://… : the screen a tap opens (the same link the Android card opens).
    public var deepLink: String
    /// The first task only: the short step list, and "+N단계 더" after it.
    public var rows: [Row]?
    public var rowsMore: String?
    /// A waiting task's answer buttons and what they act on.
    public var actions: [Action]?
    public var target: Target?
    /// What a button did, in place of the question ("보내는 중…", "허용함"); the buttons hide while it is set.
    public var note: String?
  }

  public struct ContentState: Codable, Hashable, Sendable {
    /// Waiting, running, settled, at most three; the first one is the Dynamic Island's.
    public var tasks: [LiveTask]
    /// "작업 4개 · 확인 필요 1" over the dashboard.
    public var summary: String
    /// Tasks left out of `tasks`, and the words for them ("+2개 더"; empty when none).
    public var more: Int
    public var moreLine: String
    /// MC-287: set only in an update a computer sent through the relay (the other fields are empty then): its board, sealed for
    /// this phone. MightyLiveRemote.resolve opens it and writes the state to draw.
    public var sealed: String?
    /// MC-569: one board of every task; otherwise the first task's card with the others under it.
    public var board: Bool? = nil
  }

  /// Tasks the activity draws; the rest count in `more`.
  public static let maxTasks = 3

  /// The activity's slot: one per phone, found again after a relaunch.
  public var slot: String

  public init(slot: String) {
    self.slot = slot
  }
}

/// MC-307: hands an activity button from iOS to the app's JS (MightyLiveProgressModule delivers it), and holds the button's
/// work open until JS says it is done. In the widget extension nothing delivers: iOS runs a LiveActivityIntent in the app.
@MainActor
public enum MightyLiveActions {
  /// How long a button keeps the app awake for its answer (the answer itself gives up after 15 seconds).
  static let timeoutNanos: UInt64 = 25_000_000_000

  private static var deliver: (([String: String]) -> Void)?
  private static var queued: [[String: String]] = []
  private static var waiting: [String: CheckedContinuation<Void, Never>] = [:]

  /// Runs one button: queued until JS listens, finished by JS or after the timeout.
  static func run(_ event: [String: String]) async {
    let token = UUID().uuidString
    var payload = event
    payload["token"] = token
    await withCheckedContinuation { (continuation: CheckedContinuation<Void, Never>) in
      waiting[token] = continuation
      if let deliver {
        deliver(payload)
      } else {
        queued.append(payload)
      }
      Task { @MainActor in
        try? await Task.sleep(nanoseconds: timeoutNanos)
        finish(token)
      }
    }
  }

  /// JS listens now: the buttons pressed before it did go to it first.
  public static func attach(_ deliver: @escaping ([String: String]) -> Void) {
    self.deliver = deliver
    let pending = queued
    queued = []
    pending.forEach(deliver)
  }

  public static func finish(_ token: String) {
    waiting.removeValue(forKey: token)?.resume()
  }
}

/// An answer button on the activity (allow, deny, once, always, a question's choice). iOS asks for the unlock first, then runs it in the app,
/// waking the app in the background when it is not running.
@available(iOS 17.0, *)
public struct MightyLiveAnswerIntent: LiveActivityIntent {
  public static let title: LocalizedStringResource = "Answer"
  public static let isDiscoverable = false
  public static let authenticationPolicy: IntentAuthenticationPolicy = .requiresAuthentication

  @Parameter(title: "Card") public var cardId: String
  @Parameter(title: "Action") public var action: String
  @Parameter(title: "Pairing") public var storageId: String
  @Parameter(title: "Pane") public var sessionId: String
  @Parameter(title: "Request") public var requestId: String
  @Parameter(title: "Run") public var runId: String
  @Parameter(title: "Buttons") public var buttons: String

  public init() {}

  public init(cardId: String, action: String, target: MightyLiveActivityAttributes.Target) {
    self.cardId = cardId
    self.action = action
    self.storageId = target.storageId
    self.sessionId = target.sessionId
    self.requestId = target.requestId ?? ""
    self.runId = target.runId ?? ""
    self.buttons = target.buttons ?? ""
  }

  public func perform() async throws -> some IntentResult {
    var event = [
      "cardId": cardId, "action": action, "storageId": storageId, "sessionId": sessionId,
    ]
    if !requestId.isEmpty { event["requestId"] = requestId }
    if !runId.isEmpty { event["runId"] = runId }
    if !buttons.isEmpty { event["buttons"] = buttons }
    await MightyLiveActions.run(event)
    return .result()
  }
}
