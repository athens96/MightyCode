import ActivityKit
import ExpoModulesCore
import Foundation
import WidgetKit

/// iOS side of the live progress card (MC-286, MC-307): one Live Activity for the phone, on the lock screen and in the
/// Dynamic Island, holding every running task (src/lib/push/live-activity.ts builds its state). Android draws the same
/// cards as notifications (android/…/MightyLiveProgressModule.kt).
///
/// The app updates the activity itself, while it runs (in front, or woken by a silent push); iOS lets an app start one
/// only while it is in front, so a start from the background fails and the regular notifications stay. MC-287: the activity
/// takes push updates too (`pushType: .token`): its token goes to JS (`onLiveToken`), which gives it to the relay, and the paired
/// computers then update it through the relay while the app is closed (MightyLiveRemote.swift opens what they send).
public final class MightyLiveProgressModule: Module {
  /// ActivityKit takes a state of at most 4 KB.
  static let maxStateBytes = 4096
  static let maxTasks = 3

  private typealias LiveActivity = Activity<MightyLiveActivityAttributes>

  private static func live() -> [LiveActivity] {
    LiveActivity.activities.filter { $0.activityState == .active || $0.activityState == .stale }
  }

  private static func find(_ id: String) -> LiveActivity? {
    live().first { $0.attributes.slot == id }
  }

  /// Whether JS listens for the activity's push token, and the activities whose token is already followed.
  private let tokens = NSLock()
  private var tokenDelivery = false
  private var followed = Set<String>()

  private func sendToken(_ token: String) {
    sendEvent("onLiveToken", ["token": token])
  }

  /// Follows an activity's push token (it can change while the activity runs) until the activity ends, when JS hears '' (the
  /// relay should forget the token).
  private func follow(_ activity: LiveActivity) {
    tokens.lock()
    let start = tokenDelivery && followed.insert(activity.id).inserted
    tokens.unlock()
    guard start else { return }
    if let token = activity.pushToken { sendToken(Self.hex(token)) }
    Task { [weak self] in
      for await token in activity.pushTokenUpdates {
        self?.sendToken(Self.hex(token))
      }
    }
    Task { [weak self] in
      for await state in activity.activityStateUpdates where state == .ended || state == .dismissed {
        self?.sendToken("")
        break
      }
    }
  }

  private static func hex(_ data: Data) -> String {
    data.map { String(format: "%02x", $0) }.joined()
  }

  /// The state JS sends as JSON, or nil when it does not decode or is too large for ActivityKit.
  private static func decode(_ json: String) -> MightyLiveActivityAttributes.ContentState? {
    guard let data = json.data(using: .utf8), data.count <= maxStateBytes,
      var state = try? JSONDecoder().decode(MightyLiveActivityAttributes.ContentState.self, from: data)
    else { return nil }
    if state.tasks.count > maxTasks {
      state.more += state.tasks.count - maxTasks
      state.tasks = Array(state.tasks.prefix(maxTasks))
    }
    return state
  }

  public func definition() -> ModuleDefinition {
    Name("MightyLiveProgress")

    Events("onLiveAction", "onLiveToken")

    AsyncFunction("setHomeWidget") { (json: String?) -> Bool in
      let ok = MightyHomeStore.write(json)
      WidgetCenter.shared.reloadTimelines(ofKind: MightyHomeSnapshot.kind)
      return ok
    }

    Function("isLiveActivitySupported") { () -> Bool in
      ActivityAuthorizationInfo().areActivitiesEnabled
    }

    /// Updates the slot's activity, or starts one (only while the app is in front). `staleAfterSec` marks it stale when
    /// no newer update comes in that long (the longest running card's timeout), so tasks the host stopped telling about
    /// do not look live.
    AsyncFunction("startOrUpdateActivity") { [weak self] (id: String, json: String, staleAfterSec: Double) async -> Bool in
      guard let state = Self.decode(json) else { return false }
      // An activity of another slot is one task's card from a build before MC-307: this one shows its task now.
      for activity in LiveActivity.activities where activity.attributes.slot != id {
        await activity.end(nil, dismissalPolicy: .immediate)
      }
      let content = ActivityContent(
        state: state,
        staleDate: staleAfterSec > 0 ? Date().addingTimeInterval(staleAfterSec) : nil
      )
      if let activity = Self.find(id) {
        MightyLiveRemote.rememberAppBoard(state)
        await activity.update(content)
        self?.follow(activity)
        return true
      }
      guard ActivityAuthorizationInfo().areActivitiesEnabled else { return false }
      // One activity for the phone: an ended one still showing its results, or one of an older build, makes way.
      for activity in LiveActivity.activities {
        await activity.end(nil, dismissalPolicy: .immediate)
      }
      MightyLiveRemote.forgetBoards()
      MightyLiveRemote.rememberAppBoard(state)
      let attributes = MightyLiveActivityAttributes(slot: id)
      // A token lets the computers update it through the relay; a build without push (no aps-environment) starts it without.
      if let activity = try? LiveActivity.request(attributes: attributes, content: content, pushType: .token) {
        self?.follow(activity)
        return true
      }
      return (try? LiveActivity.request(attributes: attributes, content: content, pushType: nil)) != nil
    }

    /// Ends the slot's activity: with `finalJson` it shows that state until `dismissAfterSec` (0 or less: at once).
    AsyncFunction("endActivity") { (id: String, finalJson: String?, dismissAfterSec: Double) async -> Bool in
      guard let activity = LiveActivity.activities.first(where: { $0.attributes.slot == id }) else { return false }
      let content = finalJson.flatMap(Self.decode).map { ActivityContent(state: $0, staleDate: nil) }
      let policy: ActivityUIDismissalPolicy =
        content != nil && dismissAfterSec > 0 ? .after(Date().addingTimeInterval(dismissAfterSec)) : .immediate
      if let state = content?.state { MightyLiveRemote.rememberAppBoard(state) } else { MightyLiveRemote.forgetBoards() }
      await activity.end(content, dismissalPolicy: policy)
      return true
    }

    /// The state the slot's running activity shows now, as JSON (JS reads its tasks back after a relaunch). A computer's update
    /// through the relay is read as the widget draws it, so JS takes its tasks too.
    Function("currentState") { (id: String) -> String? in
      guard let activity = Self.find(id),
        let data = try? JSONEncoder().encode(MightyLiveRemote.resolve(activity.content.state))
      else { return nil }
      return String(data: data, encoding: .utf8)
    }

    /// MC-287: JS listens for the activity's push token now; the running activity's comes at once.
    Function("startTokenDelivery") { [weak self] in
      guard let self else { return }
      self.tokens.lock()
      self.tokenDelivery = true
      self.tokens.unlock()
      for activity in Self.live() {
        self.follow(activity)
      }
    }

    /// MC-287: the pairings' keys and the words the widget writes a computer's board with (JS `setLiveActivityRemote`).
    Function("setRemoteConfig") { (json: String) -> Bool in
      MightyLiveRemote.setConfig(json)
    }

    /// MC-307: JS listens for the activity's buttons now; the ones pressed before go to it first.
    Function("startActionDelivery") { [weak self] in
      Task { @MainActor in
        MightyLiveActions.attach { event in
          self?.sendEvent("onLiveAction", event.mapValues { $0 as Any? })
        }
      }
    }

    /// JS finished a button's work: iOS may let the app sleep again.
    Function("finishAction") { (token: String) in
      Task { @MainActor in
        MightyLiveActions.finish(token)
      }
    }

    AsyncFunction("endAll") { () async -> Bool in
      MightyLiveRemote.forgetBoards()
      for activity in LiveActivity.activities {
        await activity.end(nil, dismissalPolicy: .immediate)
      }
      return true
    }
  }
}
