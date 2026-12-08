import ActivityKit
import Foundation

// One running task's Live Activity (MC-286). This file is compiled twice: into this module (which starts, updates and
// ends the activity) and into the widget extension (which draws it); plugins/with-ios-live-activity.js copies it there.
// ActivityKit matches the two by the type's name, so the name and the fields must stay the same in both.
public struct MightyLiveActivityAttributes: ActivityAttributes {
  public struct ContentState: Codable, Hashable {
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
    /// When the run started, for the elapsed timer; nil when unknown.
    public var startedAt: Date?
    /// The result line of a completed or failed run.
    public var resultLine: String?
    /// The run waits for the user (permission, question, plan).
    public var waiting: Bool
    /// mightycode://… : the screen a tap opens (the same link the Android card opens).
    public var deepLink: String

    public init(
      title: String, hostName: String, stepTitle: String, nextTitle: String?, stepIndex: Int, stepTotal: Int,
      percent: Int, phase: String, segments: String, contentLine: String, startedAt: Date?, resultLine: String?,
      waiting: Bool, deepLink: String
    ) {
      self.title = title
      self.hostName = hostName
      self.stepTitle = stepTitle
      self.nextTitle = nextTitle
      self.stepIndex = stepIndex
      self.stepTotal = stepTotal
      self.percent = percent
      self.phase = phase
      self.segments = segments
      self.contentLine = contentLine
      self.startedAt = startedAt
      self.resultLine = resultLine
      self.waiting = waiting
      self.deepLink = deepLink
    }
  }

  /// The card's slot (`live:<storageId>:<sessionId>`): one activity per slot, found again after a relaunch.
  public var slot: String

  public init(slot: String) {
    self.slot = slot
  }
}
