import ActivityKit
import SwiftUI
import WidgetKit

// The widget extension that draws the phone's Live Activity (MC-286, MC-307). On the lock screen one task is a task card
// (design B: a ring with n/m, the current step, the task and computer, the elapsed time, a bar of the plan's steps) with
// its step list; several tasks are the first one's card with a line for each of the others, or one board of them all
// (MC-569, the app's setting), the waiting one with its answer buttons. The
// Dynamic Island shows the first task, and its step list when long-pressed (H7). plugins/with-ios-live-activity.js
// builds it as the MightyLiveActivity target; the state comes from MightyLiveActivityAttributes.swift (one file,
// compiled into the app module and here). MC-287: an update a computer sent through the relay while the app is closed carries
// its board sealed; MightyLiveRemote.swift opens it and writes the state drawn here.

@main
struct MightyLiveActivityBundle: WidgetBundle {
  var body: some Widget {
    MightyLiveActivityWidget()
    MightyHomeWidget()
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

private typealias LiveTask = MightyLiveActivityAttributes.LiveTask

/// What the views read off one task.
private struct LiveLook {
  let task: LiveTask
  let stale: Bool

  var completed: Bool { task.phase == "completed" }
  var failed: Bool { task.phase == "failed" }
  var stopped: Bool { task.phase == "stopped" }
  var settled: Bool { completed || failed || stopped }
  var waiting: Bool { (task.waiting || task.phase == "waiting") && task.note == nil }
  var hasPlan: Bool { task.stepTotal > 0 && task.stepIndex > 0 }

  /// A waiting task's answer buttons, while no answer is on its way.
  var answers: [MightyLiveActivityAttributes.Action] {
    guard task.note == nil, task.target != nil else { return [] }
    return Array((task.actions ?? []).prefix(3))
  }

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
    hasPlan ? "\(min(task.stepIndex, task.stepTotal))/\(task.stepTotal)" : nil
  }

  /// The ring's filled part: the current step half done (3/7 → 36%), all of it when completed, else the percent.
  var fraction: Double {
    if completed { return 1 }
    if hasPlan {
      return min(1, max(0, (Double(min(task.stepIndex, task.stepTotal)) - 0.5) / Double(task.stepTotal)))
    }
    return min(1, max(0.08, Double(task.percent) / 100))
  }

  var headline: String {
    if settled, let result = task.resultLine, !result.isEmpty { return result }
    return task.stepTitle.isEmpty ? task.title : task.stepTitle
  }

  /// A second line under the headline: what a button did, the question while waiting, what happens now while running.
  var detail: String? {
    if let note = task.note, !note.isEmpty { return note }
    if settled { return nil }
    let line = task.contentLine.trimmingCharacters(in: .whitespaces)
    if line.isEmpty || line == headline { return nil }
    return line
  }

  var source: String {
    let name = task.title == headline ? "" : task.title
    return [name, task.hostName].filter { !$0.isEmpty }.joined(separator: " · ")
  }

  var next: String? {
    guard !settled, let next = task.nextTitle, !next.isEmpty else { return nil }
    return String(format: text("live.next"), next)
  }

  var startedAt: Date? {
    task.startedAtMs > 0 ? Date(timeIntervalSince1970: task.startedAtMs / 1000) : nil
  }

  var glyph: String {
    if waiting { return "pause.fill" }
    switch task.phase {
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
    URL(string: task.deepLink)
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
  var height: CGFloat = 5

  var body: some View {
    let cells = Array(look.task.segments)
    if cells.isEmpty {
      ProgressView(value: Double(look.completed ? 100 : look.task.percent), total: 100)
        .progressViewStyle(.linear)
        .tint(look.accent)
    } else {
      HStack(spacing: cells.count > 20 ? 1.5 : 3) {
        ForEach(Array(cells.enumerated()), id: \.offset) { _, cell in
          RoundedRectangle(cornerRadius: height / 2)
            .fill(color(for: cell))
            .frame(height: height)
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

/// The short step list (H7): ✓ done, ● now, ○ next, ✕ failed, with "+N단계 더" after the last row.
private struct StepList: View {
  let look: LiveLook
  let rows: [MightyLiveActivityAttributes.Row]

  var body: some View {
    VStack(alignment: .leading, spacing: 1) {
      ForEach(Array(rows.enumerated()), id: \.offset) { index, row in
        HStack(spacing: 6) {
          Text(mark(row.state))
            .font(.system(size: 10, weight: .bold))
            .foregroundColor(markColor(row.state))
            .frame(width: 12)
          Text(row.label)
            .font(.system(size: 12, weight: row.state == "c" ? .bold : .regular))
            .foregroundColor(row.state == "c" ? .white : row.state == "d" ? Palette.muted : .white.opacity(0.78))
            .lineLimit(1)
          Spacer(minLength: 4)
          if index == rows.count - 1, let more = look.task.rowsMore, !more.isEmpty {
            Text(more)
              .font(.system(size: 11))
              .foregroundColor(Palette.muted)
              .lineLimit(1)
          }
        }
        .frame(height: 14)
      }
    }
  }

  private func mark(_ state: String) -> String {
    switch state {
    case "d": return "✓"
    case "c": return "●"
    case "f": return "✕"
    default: return "○"
    }
  }

  private func markColor(_ state: String) -> Color {
    switch state {
    case "d": return Palette.done
    case "c": return look.accent
    case "f": return Palette.failed
    default: return Palette.muted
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
    } else if let started = look.startedAt {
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

/// MC-307: the answer buttons of a waiting task, run in place (iOS 17+, after the unlock); 열기 before iOS 17.
private struct AnswerButtons: View {
  let look: LiveLook
  var compact = false

  var body: some View {
    if #available(iOS 17.0, *), let target = look.task.target, !look.answers.isEmpty {
      HStack(spacing: compact ? 5 : 8) {
        ForEach(Array(look.answers.enumerated()), id: \.offset) { index, action in
          Button(intent: MightyLiveAnswerIntent(cardId: look.task.id, action: action.id, target: target)) {
            Text(action.title)
              .font(.system(size: compact ? 11.5 : 12.5, weight: .bold))
              .foregroundColor(index == 0 ? Palette.waitInk : .white)
              .lineLimit(1)
              .padding(.horizontal, compact ? 9 : 14)
              .padding(.vertical, compact ? 4 : 6)
              .background(Capsule().fill(index == 0 ? Palette.wait : Palette.rail))
          }
          .buttonStyle(.plain)
        }
      }
    } else if !compact {
      OpenButton(look: look)
    }
  }
}

/// One task on the lock screen: the card, with the step list while it runs, or the answer buttons while it waits.
private struct TaskCard: View {
  let look: LiveLook
  /// Other tasks follow under it: no step list, and less room.
  var short = false

  var body: some View {
    let rows = short || look.settled || look.waiting ? [] : (look.task.rows ?? [])
    VStack(alignment: .leading, spacing: short ? 7 : rows.isEmpty ? 10 : 6) {
      HStack(alignment: .center, spacing: 12) {
        ProgressRing(look: look, size: rows.isEmpty ? 44 : 40)
        VStack(alignment: .leading, spacing: 2) {
          Text(look.headline)
            .font(.system(size: 15, weight: .heavy))
            .foregroundColor(.white)
            .lineLimit(look.settled ? 2 : 1)
          // The list says what happens next, so a running card keeps only two lines over it.
          if rows.isEmpty, let detail = look.detail {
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
      if !rows.isEmpty {
        StepList(look: look, rows: rows)
      }
      HStack(alignment: .center, spacing: 10) {
        StepBar(look: look).frame(minWidth: 40)
        if look.answers.isEmpty {
          OpenButton(look: look)
        } else {
          AnswerButtons(look: look)
        }
      }
    }
    .padding(.horizontal, 14)
    .padding(.vertical, short ? 8 : rows.isEmpty ? 12 : 10)
  }
}

/// A small round mark for a task's line: ! waiting, ✓ done, ✕ failed, else the phase's glyph.
private struct Badge: View {
  let look: LiveLook
  var size: CGFloat = 22

  var body: some View {
    ZStack {
      Circle().fill(look.accent)
      Image(systemName: look.waiting ? "exclamationmark" : look.glyph)
        .font(.system(size: size * 0.45, weight: .bold))
        .foregroundColor(look.waiting ? Palette.waitInk : .white)
    }
    .frame(width: size, height: size)
  }
}

/// One line of the tasks under the first one: its mark, name and n/m (MC-569).
private struct ShortRow: View {
  let look: LiveLook

  var body: some View {
    Link(destination: look.url ?? URL(string: "mightycode://")!) {
      HStack(spacing: 8) {
        Badge(look: look, size: 16)
        Text(look.task.title.isEmpty ? look.headline : look.task.title)
          .font(.system(size: 12.5, weight: .semibold))
          .foregroundColor(.white.opacity(0.9))
          .lineLimit(1)
        Spacer(minLength: 4)
        Text(look.statusWord ?? look.count ?? "")
          .font(.system(size: 11.5, weight: .bold))
          .monospacedDigit()
          .foregroundColor(look.statusWord == nil ? Palette.runText : look.statusColor)
          .lineLimit(1)
      }
      .frame(height: 17)
    }
  }
}

/// MC-569: a card for the first task (the one that waits, else the one in front) with the others as a line each under it.
private struct FrontCard: View {
  let state: MightyLiveActivityAttributes.ContentState
  let stale: Bool

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      if let task = state.tasks.first {
        TaskCard(look: LiveLook(task: task, stale: stale), short: true)
      }
      VStack(alignment: .leading, spacing: 3) {
        ForEach(Array(state.tasks.dropFirst().enumerated()), id: \.offset) { _, task in
          ShortRow(look: LiveLook(task: task, stale: stale))
        }
        if !state.moreLine.isEmpty && state.tasks.count < 3 {
          Text(state.moreLine).font(.system(size: 11)).foregroundColor(Palette.muted).lineLimit(1)
        }
      }
      .padding(.horizontal, 14)
      .padding(.bottom, 8)
    }
  }
}

/// MC-569: every task on one board: 답 필요 N · 진행 M, a line each, and the waiting one's question with its buttons under it.
private struct Board: View {
  let state: MightyLiveActivityAttributes.ContentState
  let stale: Bool

  var body: some View {
    let looks = state.tasks.map { LiveLook(task: $0, stale: stale) }
    let asking = looks.first.flatMap { $0.answers.isEmpty ? nil : $0 }
    VStack(alignment: .leading, spacing: 5) {
      HStack(spacing: 6) {
        Text(state.summary).font(.system(size: 12.5, weight: .bold)).foregroundColor(.white).lineLimit(1)
        Spacer(minLength: 4)
        if !state.moreLine.isEmpty {
          Text(state.moreLine).font(.system(size: 11.5)).foregroundColor(Palette.muted).lineLimit(1)
        }
      }
      ForEach(Array(looks.enumerated()), id: \.offset) { index, look in
        ShortRow(look: look)
        if index == 0, look.waiting || look.task.note != nil, let detail = look.detail {
          Text(detail).font(.system(size: 12)).foregroundColor(Palette.wait).lineLimit(1).padding(.leading, 24)
        }
      }
      if let asking {
        AnswerButtons(look: asking).padding(.top, 2)
      }
    }
    .padding(.horizontal, 14)
    .padding(.vertical, 9)
  }
}

private struct LockScreen: View {
  let state: MightyLiveActivityAttributes.ContentState
  let stale: Bool

  var body: some View {
    if state.tasks.count <= 1 && state.more == 0, let task = state.tasks.first {
      TaskCard(look: LiveLook(task: task, stale: stale))
    } else {
      if state.board == true {
        Board(state: state, stale: stale)
      } else {
        FrontCard(state: state, stale: stale)
      }
    }
  }
}

/// A state with no task never comes from the app; drawn as an empty run rather than crashing the widget.
private let emptyTask = LiveTask(
  id: "", title: "", hostName: "", stepTitle: "", nextTitle: nil, stepIndex: 0, stepTotal: 0, percent: 0,
  phase: "working", segments: "", contentLine: "", startedAtMs: 0, resultLine: nil, waiting: false, deepLink: "",
  rows: nil, rowsMore: nil, actions: nil, target: nil, note: nil
)

struct MightyLiveActivityWidget: Widget {
  var body: some WidgetConfiguration {
    ActivityConfiguration(for: MightyLiveActivityAttributes.self) { context in
      let state = MightyLiveRemote.resolve(context.state)
      let first = LiveLook(task: state.tasks.first ?? emptyTask, stale: context.isStale)
      LockScreen(state: state, stale: context.isStale)
        .activityBackgroundTint(Palette.card.opacity(0.92))
        .activitySystemActionForegroundColor(.white)
        .widgetURL(first.url)
    } dynamicIsland: { context in
      let look = LiveLook(task: MightyLiveRemote.resolve(context.state).tasks.first ?? emptyTask, stale: context.isStale)
      let rows = look.settled || look.waiting ? [] : (look.task.rows ?? [])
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
            if let line = look.waiting || look.task.note != nil ? look.detail : (rows.isEmpty ? look.next ?? look.detail : nil) {
              Text(line)
                .font(.system(size: 12))
                .foregroundColor(look.waiting || look.task.note != nil ? Palette.wait : Palette.muted)
                .lineLimit(1)
            }
          }
          .frame(maxWidth: .infinity, alignment: .leading)
        }
        DynamicIslandExpandedRegion(.trailing) {
          Trailing(look: look).padding(.trailing, 4)
        }
        DynamicIslandExpandedRegion(.bottom) {
          VStack(alignment: .leading, spacing: 6) {
            if !rows.isEmpty {
              StepList(look: look, rows: rows)
            }
            HStack(spacing: 10) {
              StepBar(look: look)
              if look.answers.isEmpty {
                OpenButton(look: look)
              } else {
                AnswerButtons(look: look)
              }
            }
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
