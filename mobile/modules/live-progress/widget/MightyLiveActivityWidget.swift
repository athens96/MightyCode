import ActivityKit
import SwiftUI
import WidgetKit

// The widget extension that draws the Live Activity of a running task (MC-286): the lock screen card (the approved
// design B: a ring with n/m, the current step, the task and computer, the elapsed time and a bar of the plan's steps)
// and the Dynamic Island. plugins/with-ios-live-activity.js builds it as the MightyLiveActivity target; the state comes
// from MightyLiveActivityAttributes.swift (one file, compiled into the app module and here).

@main
struct MightyLiveActivityBundle: WidgetBundle {
  var body: some Widget {
    MightyLiveActivityWidget()
  }
}

private enum Palette {
  static let run = Color(red: 0x2A / 255, green: 0x5F / 255, blue: 0xEE / 255)
  static let wait = Color(red: 0xFF / 255, green: 0xA8 / 255, blue: 0x1F / 255)
  static let done = Color(red: 0x08 / 255, green: 0x80 / 255, blue: 0x4A / 255)
  static let failed = Color(red: 0xD4 / 255, green: 0x2F / 255, blue: 0x22 / 255)
  static let stopped = Color(red: 0x66 / 255, green: 0x70 / 255, blue: 0x85 / 255)
  /// The n/m and short words on a dark background (the run blue is too dark there).
  static let runText = Color(red: 0x8F / 255, green: 0xB0 / 255, blue: 0xFF / 255)
  static let card = Color(red: 0x1E / 255, green: 0x20 / 255, blue: 0x26 / 255)
  static let muted = Color(red: 0xA9 / 255, green: 0xAF / 255, blue: 0xBA / 255)
  static let rail = Color(red: 0x45 / 255, green: 0x4A / 255, blue: 0x55 / 255)
  static let waitInk = Color(red: 0x2B / 255, green: 0x1B / 255, blue: 0x00 / 255)
}

private func text(_ key: String) -> String {
  NSLocalizedString(key, comment: "")
}

/// What the views read off one state.
private struct LiveLook {
  let state: MightyLiveActivityAttributes.ContentState
  let stale: Bool

  var completed: Bool { state.phase == "completed" }
  var failed: Bool { state.phase == "failed" }
  var stopped: Bool { state.phase == "stopped" }
  var settled: Bool { completed || failed || stopped }
  var waiting: Bool { state.waiting || state.phase == "waiting" }
  var hasPlan: Bool { state.stepTotal > 0 && state.stepIndex > 0 }

  var accent: Color {
    if completed { return Palette.done }
    if failed { return Palette.failed }
    if stopped || stale { return Palette.stopped }
    if waiting { return Palette.wait }
    return Palette.run
  }

  /// The short word in place of n/m: 확인 while waiting, 완료 / 실패 / 중지 when the run ended.
  var statusWord: String? {
    if waiting { return text("live.waiting") }
    if completed { return text("live.done") }
    if failed { return text("live.failed") }
    if stopped { return text("live.stopped") }
    return nil
  }

  var statusColor: Color {
    waiting ? Palette.wait : accent
  }

  var count: String? {
    hasPlan ? "\(min(state.stepIndex, state.stepTotal))/\(state.stepTotal)" : nil
  }

  /// The ring's filled part: the current step half done (3/7 → 36%), all of it when completed, else the percent.
  var fraction: Double {
    if completed { return 1 }
    if hasPlan {
      return min(1, max(0, (Double(min(state.stepIndex, state.stepTotal)) - 0.5) / Double(state.stepTotal)))
    }
    return min(1, max(0.08, Double(state.percent) / 100))
  }

  var headline: String {
    if settled, let result = state.resultLine, !result.isEmpty { return result }
    return state.stepTitle.isEmpty ? state.title : state.stepTitle
  }

  /// A second line under the headline: the question while waiting, what happens now while running.
  var detail: String? {
    if settled { return nil }
    let line = state.contentLine.trimmingCharacters(in: .whitespaces)
    if line.isEmpty || line == headline { return nil }
    return line
  }

  var source: String {
    let task = state.title == headline ? "" : state.title
    return [task, state.hostName].filter { !$0.isEmpty }.joined(separator: " · ")
  }

  var next: String? {
    guard !settled, let next = state.nextTitle, !next.isEmpty else { return nil }
    return String(format: text("live.next"), next)
  }

  var glyph: String {
    if waiting { return "pause.fill" }
    switch state.phase {
    case "completed": return "checkmark"
    case "failed": return "xmark"
    case "stopped": return "stop.fill"
    case "analyzing": return "magnifyingglass"
    case "verifying": return "checkmark.shield.fill"
    case "finishing": return "flag.fill"
    case "starting": return "play.fill"
    default: return "pencil"
    }
  }

  var url: URL? {
    URL(string: state.deepLink)
  }
}

private struct ProgressRing: View {
  let look: LiveLook
  var size: CGFloat = 44
  var line: CGFloat = 4
  var showsCount = true

  var body: some View {
    ZStack {
      Circle().stroke(Palette.rail, lineWidth: line)
      Circle()
        .trim(from: 0, to: look.fraction)
        .stroke(look.accent, style: StrokeStyle(lineWidth: line, lineCap: .round))
        .rotationEffect(.degrees(-90))
      if showsCount {
        Group {
          if let count = look.count {
            Text(count).font(.system(size: count.count > 4 ? 10 : 12, weight: .heavy)).monospacedDigit()
          } else if look.completed {
            Image(systemName: "checkmark").font(.system(size: 14, weight: .bold))
          } else if look.failed {
            Image(systemName: "xmark").font(.system(size: 14, weight: .bold))
          } else {
            Text("⋯").font(.system(size: 15, weight: .heavy))
          }
        }
        .foregroundColor(look.waiting ? Palette.wait : look.settled ? look.accent : Palette.runText)
        .minimumScaleFactor(0.6)
        .lineLimit(1)
        .padding(line + 1)
      }
    }
    .frame(width: size, height: size)
  }
}

/// One thin cell per plan step (done, current, pending, failed), or one plain bar for a run without a plan.
private struct StepBar: View {
  let look: LiveLook

  var body: some View {
    let cells = Array(look.state.segments)
    if cells.isEmpty {
      ProgressView(value: Double(look.completed ? 100 : look.state.percent), total: 100)
        .progressViewStyle(.linear)
        .tint(look.accent)
    } else {
      HStack(spacing: cells.count > 20 ? 1.5 : 3) {
        ForEach(Array(cells.enumerated()), id: \.offset) { _, cell in
          RoundedRectangle(cornerRadius: 2.5)
            .fill(color(for: cell))
            .frame(height: 5)
        }
      }
    }
  }

  private func color(for cell: Character) -> Color {
    if look.completed { return Palette.done }
    switch cell {
    case "d": return look.accent.opacity(0.55)
    case "c": return look.accent
    case "f": return Palette.failed
    default: return Palette.rail
    }
  }
}

/// The elapsed time while the run goes on; the status word once it waits or ended; 갱신 멈춤 when no update came.
private struct Trailing: View {
  let look: LiveLook

  var body: some View {
    if look.stale && !look.settled {
      Text(text("live.stale"))
        .font(.system(size: 11, weight: .semibold))
        .foregroundColor(Palette.muted)
        .lineLimit(1)
    } else if let word = look.statusWord {
      Text(word)
        .font(.system(size: 12, weight: .bold))
        .foregroundColor(look.statusColor)
        .lineLimit(1)
    } else if let started = look.state.startedAt {
      Text(started, style: .timer)
        .font(.system(size: 12))
        .monospacedDigit()
        .foregroundColor(Palette.muted)
        .multilineTextAlignment(.trailing)
        .frame(maxWidth: 56, alignment: .trailing)
    }
  }
}

private struct OpenButton: View {
  let look: LiveLook

  var body: some View {
    if let url = look.url {
      Link(destination: url) {
        Text(text("live.open"))
          .font(.system(size: 12.5, weight: .bold))
          .foregroundColor(Color(red: 0xCF / 255, green: 0xE0 / 255, blue: 0xFF / 255))
          .padding(.horizontal, 14)
          .padding(.vertical, 6)
          .background(Capsule().fill(Color(red: 0x3A / 255, green: 0x45 / 255, blue: 0x66 / 255)))
      }
    }
  }
}

private struct LockScreenCard: View {
  let look: LiveLook

  var body: some View {
    VStack(alignment: .leading, spacing: 10) {
      HStack(alignment: .center, spacing: 12) {
        ProgressRing(look: look)
        VStack(alignment: .leading, spacing: 2) {
          Text(look.headline)
            .font(.system(size: 15, weight: .heavy))
            .foregroundColor(.white)
            .lineLimit(look.settled ? 2 : 1)
          if let detail = look.detail {
            Text(detail)
              .font(.system(size: 12.5))
              .foregroundColor(look.waiting ? Palette.wait : .white.opacity(0.85))
              .lineLimit(1)
          }
          if !look.source.isEmpty {
            Text(look.source)
              .font(.system(size: 12))
              .foregroundColor(Palette.muted)
              .lineLimit(1)
          }
        }
        Spacer(minLength: 0)
        Trailing(look: look)
      }
      HStack(alignment: .center, spacing: 10) {
        StepBar(look: look)
        OpenButton(look: look)
      }
    }
    .padding(.horizontal, 14)
    .padding(.vertical, 12)
  }
}

struct MightyLiveActivityWidget: Widget {
  var body: some WidgetConfiguration {
    ActivityConfiguration(for: MightyLiveActivityAttributes.self) { context in
      let look = LiveLook(state: context.state, stale: context.isStale)
      LockScreenCard(look: look)
        .activityBackgroundTint(Palette.card.opacity(0.92))
        .activitySystemActionForegroundColor(.white)
        .widgetURL(look.url)
    } dynamicIsland: { context in
      let look = LiveLook(state: context.state, stale: context.isStale)
      return DynamicIsland {
        DynamicIslandExpandedRegion(.leading) {
          ProgressRing(look: look).padding(.leading, 4)
        }
        DynamicIslandExpandedRegion(.center) {
          VStack(alignment: .leading, spacing: 2) {
            Text(look.headline)
              .font(.system(size: 15, weight: .heavy))
              .foregroundColor(.white)
              .lineLimit(1)
            if let line = look.next ?? look.detail {
              Text(line)
                .font(.system(size: 12))
                .foregroundColor(look.waiting ? Palette.wait : Palette.muted)
                .lineLimit(1)
            }
          }
          .frame(maxWidth: .infinity, alignment: .leading)
        }
        DynamicIslandExpandedRegion(.trailing) {
          Trailing(look: look).padding(.trailing, 4)
        }
        DynamicIslandExpandedRegion(.bottom) {
          HStack(spacing: 10) {
            StepBar(look: look)
            OpenButton(look: look)
          }
          .padding(.horizontal, 4)
        }
      } compactLeading: {
        ZStack {
          Circle().fill(look.accent)
          Image(systemName: look.glyph)
            .font(.system(size: 10, weight: .bold))
            .foregroundColor(look.waiting ? Palette.waitInk : .white)
        }
        .frame(width: 20, height: 20)
      } compactTrailing: {
        if let word = look.statusWord {
          Text(word).font(.system(size: 13, weight: .bold)).foregroundColor(look.statusColor).lineLimit(1)
        } else if let count = look.count {
          Text(count).font(.system(size: 13, weight: .bold)).monospacedDigit().foregroundColor(Palette.runText)
        } else {
          ProgressRing(look: look, size: 18, line: 2.5, showsCount: false)
        }
      } minimal: {
        ProgressRing(look: look, size: 20, line: 2.5, showsCount: false)
      }
      .widgetURL(look.url)
      .keylineTint(look.accent)
    }
  }
}
