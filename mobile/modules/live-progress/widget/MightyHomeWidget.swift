import SwiftUI
import WidgetKit

private func words(_ key: String) -> String {
  NSLocalizedString("glance." + key, comment: "")
}

private struct HomeEntry: TimelineEntry {
  let date: Date
  let snapshot: MightyHomeSnapshot?
  var now: Int64 { Int64((date.timeIntervalSince1970 * 1_000).rounded()) }
}

private struct HomeProvider: TimelineProvider {
  func placeholder(in context: Context) -> HomeEntry {
    HomeEntry(date: Date(), snapshot: nil)
  }

  func getSnapshot(in context: Context, completion: @escaping (HomeEntry) -> Void) {
    // The widget gallery must never show a project's name or real account usage.
    completion(HomeEntry(date: Date(), snapshot: context.isPreview ? nil : MightyHomeStore.load()))
  }

  func getTimeline(in context: Context, completion: @escaping (Timeline<HomeEntry>) -> Void) {
    let snapshot = MightyHomeStore.load()
    let first = HomeEntry(date: Date(), snapshot: snapshot)
    let changes = snapshot?.changes(after: first.now) ?? []
    let entries = [first] + changes.map {
      HomeEntry(date: Date(timeIntervalSince1970: Double($0) / 1_000), snapshot: snapshot)
    }
    // The app reloads this kind after each material change, including a disconnect.
    completion(Timeline(entries: entries, policy: .never))
  }
}

struct MightyHomeWidget: Widget {
  var body: some WidgetConfiguration {
    StaticConfiguration(kind: MightyHomeSnapshot.kind, provider: HomeProvider()) { entry in
      if #available(iOS 17, *) {
        HomeView(entry: entry).containerBackground(for: .widget) { Color(uiColor: .systemBackground) }
      } else {
        HomeView(entry: entry).background(Color(uiColor: .systemBackground))
      }
    }
    .configurationDisplayName(Text(words("name")))
    .description(Text(words("description")))
    .supportedFamilies([.systemSmall, .systemMedium, .systemLarge])
    .contentMarginsDisabled()
  }
}

/// MC-570: a plan as a bar cut into its steps: those behind are full, the one in progress is half full, as on the
/// notification. A plan of more than ten steps is one unbroken bar.
private struct StepBar: View {
  let step: Int
  let total: Int
  let color: Color

  var body: some View {
    GeometryReader { space in
      let parts = total <= 10 ? total : 1
      let gap: CGFloat = 2
      let width = max(0, (space.size.width - gap * CGFloat(parts - 1)) / CGFloat(parts))
      HStack(spacing: gap) {
        ForEach(0..<parts, id: \.self) { index in
          let done = parts == 1 ? (CGFloat(step) - 0.5) / CGFloat(total) : min(1, max(0, CGFloat(step) - 0.5 - CGFloat(index)))
          ZStack(alignment: .leading) {
            Color.secondary.opacity(0.22)
            color.frame(width: width * done)
          }
          .frame(width: width)
          .clipShape(Capsule())
        }
      }
    }
    .frame(height: 4)
    .accessibilityHidden(true)
  }
}

/**
 * MC-570 (W2, the progress list): every task with its step bar and n/m, waiting ones first with a Reply button. The large
 * widget has what is left of the limits on one line above them, the medium one only the tasks, and the small one up to three
 * tasks without a header.
 */
private struct HomeView: View {
  let entry: HomeEntry
  @Environment(\.widgetFamily) private var family
  @Environment(\.colorScheme) private var scheme

  private let all = URL(string: "mightycode://glance")!
  private let limitsPage = URL(string: "mightycode://glance?view=limits")!
  private let limitsHelp = URL(string: "mightycode://glance?view=limits-help")!
  private let newRequest = URL(string: "mightycode://glance?view=new")!
  private var small: Bool { family == .systemSmall }
  private var large: Bool { family == .systemLarge }
  private var amber: Color {
    scheme == .dark ? Color(red: 1, green: 0.76, blue: 0.35) : Color(red: 0.61, green: 0.31, blue: 0)
  }
  private var blue: Color {
    scheme == .dark ? Color(red: 0.56, green: 0.72, blue: 1) : Color(red: 0.14, green: 0.34, blue: 0.83)
  }
  private var red: Color {
    scheme == .dark ? Color(red: 1, green: 0.54, blue: 0.5) : Color(red: 0.71, green: 0.14, blue: 0.09)
  }
  /// Reply, and a waiting task's bar: the same amber in both schemes, with dark text on it.
  private let reply = Color(red: 1, green: 0.66, blue: 0.12)
  private let onReply = Color(red: 0.23, green: 0.15, blue: 0)

  var body: some View {
    Group {
      if let snapshot = entry.snapshot, snapshot.totalHosts > 0 {
        if snapshot.connected == 0 {
          VStack(spacing: 0) {
            if !small { header(snapshot, count: nil) }
            empty(words("offline"), icon: "wifi.slash")
          }
        } else if !snapshot.showTasks(at: entry.now) || (snapshot.active > 0 && snapshot.tasks.isEmpty) {
          // MC-567: tasks known only by their number are up to date too; only an old list asks for a refresh.
          VStack(spacing: 0) {
            if !small { header(snapshot, count: nil) }
            if large { limits(snapshot, hidden: 0) }
            empty(
              snapshot.showTasks(at: entry.now) ? fill("unlisted", String(snapshot.active)) : words("refresh"), icon: "tray")
          }
        } else if snapshot.active == 0 {
          idle(snapshot)
        } else {
          // The most rows that fit at this size and text size.
          ViewThatFits(in: .vertical) {
            ForEach(Array((1...most(snapshot)).reversed()), id: \.self) { list(snapshot, count: $0) }
          }
        }
      } else {
        VStack(spacing: 0) {
          if !small { header(nil, count: nil) }
          empty(words("setup"), icon: "desktopcomputer")
        }
      }
    }
    .font(.caption2.weight(.medium))
    .lineLimit(1)
    .minimumScaleFactor(0.85)
    .dynamicTypeSize(...DynamicTypeSize.xxLarge)
    .monospacedDigit()
    .tint(.primary)
    .padding(.horizontal, small ? 13 : 16)
    .padding(.vertical, large ? 14 : 12)
    .frame(maxWidth: .infinity, maxHeight: .infinity)
    .widgetURL(tap)
    .privacySensitive()
  }

  /// The small widget is one tap: the task that waits for a reply, a new request when nothing runs, or the glance screen.
  private var tap: URL {
    guard small, let snapshot = entry.snapshot, snapshot.showTasks(at: entry.now) else { return all }
    if snapshot.active == 0 { return newRequest }
    return snapshot.tasks.first(where: \.waiting).map(answerLink) ?? all
  }

  private func taskLink(_ task: MightyHomeSnapshot.TaskRow) -> URL {
    URL(string: "mightycode://glance?task=\(task.key)") ?? all
  }

  private func answerLink(_ task: MightyHomeSnapshot.TaskRow) -> URL {
    URL(string: "mightycode://glance?task=\(task.key)&answer=1") ?? all
  }

  private func most(_ value: MightyHomeSnapshot) -> Int {
    max(1, min(value.tasks.count, small ? 3 : large ? 5 : 2))
  }

  // MARK: Header and limits

  /// `count`: said instead of the app's name when some tasks are not listed and no line below says so.
  private func header(_ value: MightyHomeSnapshot?, count: Int?) -> some View {
    HStack(spacing: 6) {
      Image("MightyHomeIcon").resizable().frame(width: 18, height: 18).clipShape(RoundedRectangle(cornerRadius: 5))
        .accessibilityHidden(true)
      ViewThatFits(in: .horizontal) {
        Text(count.map { fill("tasks_count", String($0)) } ?? "Mighty Code").font(.footnote.bold())
        Color.clear.frame(width: 0, height: 0).accessibilityHidden(true)
      }
      Spacer(minLength: 2)
      if let value {
        if value.connected < value.totalHosts {
          let range = "\(value.connected)/\(value.totalHosts)"
          HStack(spacing: 4) {
            Circle().fill(reply).frame(width: 5, height: 5)
            Text(range).fontWeight(.semibold).foregroundStyle(amber)
          }
          .padding(.horizontal, 6).padding(.vertical, 2)
          .background(reply.opacity(0.16), in: Capsule())
          .accessibilityElement(children: .ignore)
          .accessibilityLabel(words("scope") + " " + range + " " + words("connected"))
        }
        if value.updatedAt > 0 {
          let checked = words("checked") + " " + value.date.formatted(date: .abbreviated, time: .shortened)
          if value.stale(at: entry.now) {
            // MC-432: an old snapshot shows its age and a refresh mark; a tap opens the app, which reloads the widget.
            let age = ago(value.updatedAt)
            Text(age + " ↻").fontWeight(.semibold).foregroundStyle(amber)
              .accessibilityLabel(checked + ", " + age).layoutPriority(1)
          } else {
            Text(value.date, style: .time).foregroundStyle(.secondary)
              .accessibilityLabel(checked).layoutPriority(1)
          }
        }
      }
    }
    .frame(minHeight: 22)
  }

  private func period(_ row: MightyHomeSnapshot.Quota) -> String {
    row.period == "5h" ? words("hours") : row.period == "7d" ? words("week") : row.period
  }

  /// "5h 38% left", its percentage in the limit's color. MC-432: a limit past its reset says so, an old one is muted.
  private func limitText(_ row: MightyHomeSnapshot.Quota, named: Bool) -> Text {
    let name = named ? "\(row.label) \(period(row))" : period(row)
    if row.reset(at: entry.now) { return Text("\(name) \(words("reset_done"))") }
    let left = min(100, max(0, Int((100 - row.usedPercent).rounded())))
    let percent = "\(left)%"
    let color: Color = entry.now >= row.staleAt ? .secondary : left < 10 ? red : left < 30 ? amber : .primary
    let whole = fill("left", "\(name) \(percent)")
    guard let at = whole.range(of: percent, options: .backwards) else { return Text(whole) }
    return Text(whole[..<at.lowerBound]) + Text(percent).bold().foregroundColor(color) + Text(whole[at.upperBound...])
  }

  private func limitLine(_ rows: [MightyHomeSnapshot.Quota]) -> Text {
    let named = Set(rows.map(\.label)).count > 1
    return rows.enumerated().reduce(Text(verbatim: "")) { line, item in
      line + (item.offset > 0 ? Text(verbatim: " · ") : Text(verbatim: "")) + limitText(item.element, named: named)
    }
  }

  private func limitSpoken(_ row: MightyHomeSnapshot.Quota) -> String {
    let name = "\(row.label) \(period(row))"
    if row.reset(at: entry.now) { return "\(name). \(words("reset_done"))" }
    let left = min(100, max(0, Int((100 - row.usedPercent).rounded())))
    let measured = MightyHomeSnapshot.date(row.measuredAt).formatted()
    let reset = row.resetsAt.map { fill("resets", MightyHomeSnapshot.date($0).formatted()) + ". " } ?? ""
    return "\(fill("left", "\(name) \(left)%")). \(reset)\(words("timestamp")) \(measured)"
  }

  /// The limits on one line, and at its end how many tasks are not listed.
  private func limits(_ value: MightyHomeSnapshot, hidden: Int) -> some View {
    HStack(spacing: 8) {
      if !value.quotas.isEmpty {
        Link(destination: limitsPage) {
          limitLine(value.quotas).foregroundStyle(.secondary).frame(maxWidth: .infinity, alignment: .leading)
        }
        .accessibilityLabel(value.quotas.map(limitSpoken).joined(separator: ". "))
      } else if value.quotaState == .private {
        Link(destination: limitsHelp) {
          HStack(spacing: 8) {
            Text(words("off_title")).foregroundStyle(.secondary).frame(maxWidth: .infinity, alignment: .leading)
            if hidden == 0 { Text(words("how") + " ›").fontWeight(.bold).foregroundStyle(blue) }
          }
        }
        .accessibilityLabel(words("off_title") + ". " + words("how"))
      } else {
        Link(destination: limitsPage) {
          Text(words("limits") + " · " + words(value.quotaState == .expired ? "expired" : "missing"))
            .foregroundStyle(.secondary).frame(maxWidth: .infinity, alignment: .leading)
        }
      }
      if hidden > 0 {
        Link(destination: all) {
          Text(fill("more", String(hidden))).fontWeight(.bold).foregroundStyle(blue)
        }
        .layoutPriority(1)
      }
    }
    .padding(.top, 5)
  }

  // MARK: Tasks

  private func list(_ value: MightyHomeSnapshot, count: Int) -> some View {
    let ordered = value.tasks.filter(\.waiting) + value.tasks.filter { !$0.waiting }
    let rows = Array(ordered.prefix(count))
    let titles = fallbackTitles(rows)
    let hidden = value.active - rows.count
    return VStack(alignment: .leading, spacing: 0) {
      if !small { header(value, count: !large && hidden > 0 ? value.active : nil) }
      if large { limits(value, hidden: hidden) }
      ForEach(rows.indices, id: \.self) { index in
        row(rows[index], title: rows[index].title ?? titles[index])
          .padding(.top, small && index == 0 ? 0 : large ? 10 : 7)
      }
      Spacer(minLength: 0)
      if small { foot(value, hidden: hidden).padding(.top, 4) }
    }
  }

  @ViewBuilder
  private func row(_ task: MightyHomeSnapshot.TaskRow, title: String) -> some View {
    HStack(spacing: small ? 7 : 10) {
      if small {
        rowText(task, title: title)
        if task.waiting {
          Text(verbatim: "!").fontWeight(.heavy).foregroundStyle(amber)
        } else if let steps = task.steps {
          Text(verbatim: "\(steps.step)/\(steps.total)").fontWeight(.bold).foregroundStyle(.secondary)
        }
      } else {
        Link(destination: taskLink(task)) { rowText(task, title: title) }
          .accessibilityLabel(spoken(task, title: title))
        if task.waiting {
          Link(destination: answerLink(task)) {
            Text(words("answer")).fontWeight(.bold).foregroundStyle(onReply)
              .padding(.horizontal, 12).padding(.vertical, 6)
              .background(reply, in: Capsule())
          }
          .layoutPriority(1)
          .accessibilityLabel(words("answer") + ". " + title)
        } else {
          Text(task.steps.map { "\($0.step)/\($0.total)" } ?? words("running"))
            .fontWeight(.bold).foregroundStyle(.secondary).layoutPriority(1)
            .accessibilityHidden(true)
        }
      }
    }
  }

  private func rowText(_ task: MightyHomeSnapshot.TaskRow, title: String) -> some View {
    VStack(alignment: .leading, spacing: 3) {
      Text(title).font((small ? Font.caption : .footnote).weight(.semibold))
      if large { place(task) }
      if let steps = task.steps { StepBar(step: steps.step, total: steps.total, color: task.waiting ? reply : blue) }
    }
    .frame(maxWidth: .infinity, alignment: .leading)
    .contentShape(Rectangle())
  }

  @ViewBuilder
  private func place(_ task: MightyHomeSnapshot.TaskRow) -> some View {
    let name = task.host ?? task.kind.flatMap { Self.kinds[$0] }.map(words)
    if task.waiting {
      (Text(name.map { $0 + " · " } ?? "").foregroundColor(.secondary) + Text(words("waiting_reply")).foregroundColor(amber))
    } else if let name {
      Text(name).foregroundStyle(.secondary)
    }
  }

  private func spoken(_ task: MightyHomeSnapshot.TaskRow, title: String) -> String {
    [title, task.host, words(task.waiting ? "waiting" : "running"), task.steps.map { "\($0.step)/\($0.total)" }]
      .compactMap { $0 }.joined(separator: ". ")
  }

  /// The small widget's last line: its age once old, how many more tasks there are, or what is left of the first limit.
  @ViewBuilder
  private func foot(_ value: MightyHomeSnapshot, hidden: Int) -> some View {
    if value.stale(at: entry.now) {
      Text("↻ " + ago(value.updatedAt)).fontWeight(.semibold).foregroundStyle(amber)
    } else if hidden > 0 {
      Text(fill("more", String(hidden))).fontWeight(.bold).foregroundStyle(blue)
    } else if let limit = value.quotas.first {
      limitText(limit, named: false).foregroundStyle(.secondary).accessibilityLabel(limitSpoken(limit))
    }
  }

  // MARK: Nothing to list

  private func idle(_ value: MightyHomeSnapshot) -> some View {
    VStack(spacing: 0) {
      if !small { header(value, count: nil) }
      if large { limits(value, hidden: 0) }
      Spacer(minLength: 0)
      Text(words("idle")).font(.footnote.weight(.semibold)).lineLimit(2).multilineTextAlignment(.center)
      Group {
        // A small widget takes no links; its one tap is the new request.
        if small { newButton } else { Link(destination: newRequest) { newButton } }
      }
      .padding(.top, 9)
      Spacer(minLength: 0)
      if small, value.stale(at: entry.now) { foot(value, hidden: 0) }
    }
    .frame(maxWidth: .infinity)
  }

  private var newButton: some View {
    Text(words("new")).font(.caption.bold()).foregroundStyle(scheme == .dark ? Color.black : Color.white)
      .padding(.horizontal, 15).padding(.vertical, 8)
      .background(blue, in: Capsule())
  }

  private func empty(_ label: String, icon: String) -> some View {
    Label(label, systemImage: icon)
      .font(.footnote.weight(.medium)).foregroundStyle(.secondary).lineLimit(3).multilineTextAlignment(.center)
      .frame(maxWidth: .infinity, maxHeight: .infinity)
  }

  // MARK: Words

  /// Fills "%@" with the value.
  private func fill(_ key: String, _ value: String) -> String {
    words(key).replacingOccurrences(of: "%@", with: value)
  }

  /**
   * MC-432: how old a value is: minutes in the first hour, hours for the rest of that day, then "Yesterday" or a date. The
   * clock time is left out so the header fits; the spoken header still has it.
   */
  private func ago(_ at: Int64) -> String {
    let age = max(0, entry.now - at)
    let today = MightyHomeSnapshot.startOfDay(entry.now)
    let yesterday = MightyHomeSnapshot.millis(
      Calendar.current.date(byAdding: .day, value: -1, to: MightyHomeSnapshot.date(today)) ?? MightyHomeSnapshot.date(today))
    if age < MightyHomeSnapshot.hideAfter { return fill("minutes_ago", String(max(1, age / 300_000 * 5))) }
    if at >= today { return fill("hours_ago", String(age / MightyHomeSnapshot.hideAfter)) }
    if at >= yesterday { return words("yesterday") }
    return MightyHomeSnapshot.date(at).formatted(.dateTime.month(.abbreviated).day())
  }

  private static let kinds = ["session": "kind_session", "bot": "kind_bot", "loop": "kind_loop"]

  // MC-430: a hidden title reads "Chat 1", "Bot 1" or "Loop 1", numbered within its kind, instead of "Task 1".
  private func fallbackTitles(_ rows: [MightyHomeSnapshot.TaskRow]) -> [String] {
    var seen: [String: Int] = [:]
    return rows.map { row in
      let kind = row.kind ?? ""
      let number = (seen[kind] ?? 0) + 1
      seen[kind] = number
      return "\(words(Self.kinds[kind] ?? "task")) \(number)"
    }
  }
}
