import ActivityKit
import ExpoModulesCore
import Foundation

/// The state JS sends (`LiveActivityState` in src/lib/push/live-activity.ts).
struct LiveActivityStateRecord: Record {
  @Field var title: String = ""
  @Field var hostName: String = ""
  @Field var stepTitle: String = ""
  @Field var nextTitle: String?
  @Field var stepIndex: Int = 0
  @Field var stepTotal: Int = 0
  @Field var percent: Int = 0
  @Field var phase: String = "working"
  @Field var segments: String = ""
  @Field var contentLine: String = ""
  /// Epoch ms; 0 when unknown.
  @Field var startedAtMs: Double = 0
  @Field var resultLine: String?
  @Field var waiting: Bool = false
  @Field var deepLink: String = ""

  func contentState() -> MightyLiveActivityAttributes.ContentState {
    MightyLiveActivityAttributes.ContentState(
      title: title,
      hostName: hostName,
      stepTitle: stepTitle,
      nextTitle: nextTitle?.isEmpty == false ? nextTitle : nil,
      stepIndex: max(0, stepIndex),
      stepTotal: max(0, stepTotal),
      percent: min(100, max(0, percent)),
      phase: phase,
      segments: String(segments.prefix(MightyLiveProgressModule.maxSegments)),
      contentLine: contentLine,
      startedAt: startedAtMs > 0 ? Date(timeIntervalSince1970: startedAtMs / 1000) : nil,
      resultLine: resultLine?.isEmpty == false ? resultLine : nil,
      waiting: waiting,
      deepLink: deepLink
    )
  }
}

/// iOS side of the live progress card (MC-286): a Live Activity per running task on the lock screen and in the Dynamic
/// Island. Android draws the same cards as notifications (android/…/MightyLiveProgressModule.kt).
///
/// The app updates the activities itself, while it runs (in front, or woken by a silent push); iOS lets an app start
/// one only while it is in front, so a start from the background fails and the regular notifications stay.
public final class MightyLiveProgressModule: Module {
  /// Like Android's three cards: a fourth run replaces the oldest one that is not waiting for the user.
  static let maxActivities = 3
  static let maxSegments = 40

  private typealias LiveActivity = Activity<MightyLiveActivityAttributes>

  private static func live() -> [LiveActivity] {
    LiveActivity.activities.filter { $0.activityState == .active || $0.activityState == .stale }
  }

  private static func find(_ id: String) -> LiveActivity? {
    live().first { $0.attributes.slot == id }
  }

  public func definition() -> ModuleDefinition {
    Name("MightyLiveProgress")

    Function("isLiveActivitySupported") { () -> Bool in
      ActivityAuthorizationInfo().areActivitiesEnabled
    }

    /// Updates the slot's activity, or starts one (only while the app is in front). `staleAfterSec` marks it stale when
    /// no newer update comes in that long (the card's timeout), so a run the host stopped telling about does not look live.
    AsyncFunction("startOrUpdateActivity") { (id: String, state: LiveActivityStateRecord, staleAfterSec: Double) async -> Bool in
      let content = ActivityContent(
        state: state.contentState(),
        staleDate: staleAfterSec > 0 ? Date().addingTimeInterval(staleAfterSec) : nil
      )
      if let activity = Self.find(id) {
        await activity.update(content)
        return true
      }
      guard ActivityAuthorizationInfo().areActivitiesEnabled else { return false }
      let running = Self.live()
      if running.count >= Self.maxActivities {
        let replaceable = running
          .filter { !$0.content.state.waiting }
          .min { ($0.content.state.startedAt ?? .distantPast) < ($1.content.state.startedAt ?? .distantPast) }
        guard let oldest = replaceable else { return false }
        await oldest.end(nil, dismissalPolicy: .immediate)
      }
      do {
        _ = try LiveActivity.request(
          attributes: MightyLiveActivityAttributes(slot: id),
          content: content,
          pushType: nil
        )
        return true
      } catch {
        return false
      }
    }

    /// Ends the slot's activity: with `finalState` it shows that result until `dismissAfterSec` (0 or less: at once).
    AsyncFunction("endActivity") { (id: String, finalState: LiveActivityStateRecord?, dismissAfterSec: Double) async -> Bool in
      guard let activity = Self.find(id) else { return false }
      let content = finalState.map { ActivityContent(state: $0.contentState(), staleDate: nil) }
      let policy: ActivityUIDismissalPolicy =
        content != nil && dismissAfterSec > 0 ? .after(Date().addingTimeInterval(dismissAfterSec)) : .immediate
      await activity.end(content, dismissalPolicy: policy)
      return true
    }

    AsyncFunction("endAll") { () async -> Bool in
      for activity in LiveActivity.activities {
        await activity.end(nil, dismissalPolicy: .immediate)
      }
      return true
    }
  }
}
