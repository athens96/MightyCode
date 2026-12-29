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
    .supportedFamilies([.systemMedium, .systemLarge])
    .contentMarginsDisabled()
  }
}

private struct HomeView: View {
  let entry: HomeEntry
  @Environment(\.widgetFamily) private var family
  @Environment(\.colorScheme) private var scheme
  @Environment(\.dynamicTypeSize) private var typeSize

  private let all = URL(string: "mightycode://glance")!
  private let usage = URL(string: "mightycode://glance?view=usage")!
  private var large: Bool { family == .systemLarge }
  /**
   * MC-473: the reduced composition (a short label, no notes under the rings, no settings line) only where the C2 one no
   * longer fits, as on Android: from xxxLarge (about 1.35x, Android's large text), and on the medium widget from xxLarge.
   * The large widget keeps C2 at xLarge and xxLarge; the text itself stops growing at xxLarge (`dynamicTypeSize` below).
   */
  private var simplified: Bool { typeSize >= .xxxLarge || (!large && typeSize >= .xxLarge) }
  /** Two task rows from xxLarge leave the large widget room for the week chart and the alert. */
  private var fewerRows: Bool { typeSize >= .xxLarge }
  private var amber: Color {
    scheme == .dark ? Color(red: 1, green: 0.76, blue: 0.35) : Color(red: 0.61, green: 0.31, blue: 0)
  }
  private var blue: Color {
    scheme == .dark ? Color(red: 0.56, green: 0.72, blue: 1) : Color(red: 0.14, green: 0.34, blue: 0.83)
  }

  var body: some View {
    VStack(spacing: 0) {
      header
      if let snapshot = entry.snapshot, snapshot.totalHosts > 0 {
        if snapshot.connected > 0 {
          Spacer(minLength: 4)
          // MC-431 (option C): today's cost and activity on the left, the account limits as rings on the right.
          HStack(alignment: .top, spacing: 10) {
            summary(snapshot)
            limits(snapshot)
          }
          if large {
            if snapshot.quotas.isEmpty, snapshot.quotaState == .private, !simplified {
              // MC-436 (C2): one line that says where to turn shared limits on, under the empty rings.
              Link(destination: usage) {
                Text(words("share_hint")).foregroundStyle(.secondary)
                  .frame(maxWidth: .infinity, alignment: .leading)
              }
              .padding(.top, 4)
            }
            if let line = limitAlert(snapshot) {
              Link(destination: usage) {
                Text(line).fontWeight(.semibold).foregroundStyle(amber)
                  .frame(maxWidth: .infinity, alignment: .leading)
              }
              .padding(.top, 6)
            }
            week(snapshot)
            Spacer(minLength: 4)
            Divider()
            taskList(snapshot)
            // MC-436: a short list shares the spare height with the gap above it instead of leaving the bottom empty.
            Spacer(minLength: 0)
          } else {
            Spacer(minLength: 0)
          }
        } else {
          empty(words("unavailable"), icon: "wifi.slash")
        }
      } else {
        empty(words("setup"), icon: "desktopcomputer")
      }
    }
    .font(.caption2.weight(.medium))
    .lineLimit(1)
    .minimumScaleFactor(0.8)
    .dynamicTypeSize(...DynamicTypeSize.xxLarge)
    .monospacedDigit()
    .tint(.primary)
    .padding(.horizontal, 14)
    .padding(.vertical, large ? 14 : 10)
    .frame(maxWidth: .infinity, maxHeight: .infinity)
    .widgetURL(all)
    .privacySensitive()
  }

  private var header: some View {
    HStack(spacing: 5) {
      Image("MightyHomeIcon").resizable().frame(width: 17, height: 17).clipShape(RoundedRectangle(cornerRadius: 4))
        .accessibilityHidden(true)
      ViewThatFits(in: .horizontal) {
        Text(verbatim: "Mighty Code").font(.footnote.bold())
        Color.clear.frame(width: 0, height: 0).accessibilityHidden(true)
      }
      Spacer(minLength: 2)
      if let snapshot = entry.snapshot, snapshot.totalHosts > 0 {
        let isStale = snapshot.updatedAt > 0 && snapshot.stale(at: entry.now)
        let range = "\(snapshot.connected)/\(snapshot.totalHosts)"
        // MC-436: the connection count is a small outlined chip, as in the C mockup.
        Text(isStale ? range : range + " " + words("connected"))
          .foregroundStyle(snapshot.connected < snapshot.totalHosts ? amber : .secondary)
          .padding(.horizontal, 6).padding(.vertical, 1)
          .overlay(Capsule().stroke(Color.secondary.opacity(0.3), lineWidth: 1))
          .accessibilityLabel(words("scope") + " " + range + " " + words("connected"))
        if snapshot.updatedAt > 0 {
          let checked = words("checked") + " " + snapshot.date.formatted(date: .abbreviated, time: .shortened)
          if isStale {
            // MC-432: an old snapshot shows its age and a refresh mark; a tap opens the app, which reloads the widget.
            let age = ago(snapshot.updatedAt)
            Text(age + " ↻").fontWeight(.semibold).foregroundStyle(amber)
              .accessibilityLabel(checked + ", " + age).layoutPriority(1)
          } else {
            Text(snapshot.date, style: .time).foregroundStyle(.secondary)
              .accessibilityLabel(checked).layoutPriority(1)
          }
        }
      }
    }
  }

  private func empty(_ label: String, icon: String) -> some View {
    Label(label, systemImage: icon)
      .font(.footnote.weight(.medium)).foregroundStyle(.secondary).lineLimit(2)
      .frame(maxWidth: .infinity, maxHeight: .infinity)
  }

  /// "$" and two decimals in every language, the same as the Android widget; whole dollars from $1,000.
  private func money(_ usd: Double) -> String {
    "$" + usd.formatted(.number.precision(.fractionLength(usd >= 1_000 ? 0 : 2)))
  }

  private func compact(_ number: Int64) -> String {
    number.formatted(.number.notation(.compactName).precision(.fractionLength(0...1)))
  }

  /// Fills Android-style "%1$s" placeholders, so both platforms share one catalog string.
  private func fill(_ key: String, _ values: String...) -> String {
    var text = words(key)
    for (index, value) in values.enumerated() { text = text.replacingOccurrences(of: "%\(index + 1)$s", with: value) }
    return text.replacingOccurrences(of: "%@", with: values.first ?? "").replacingOccurrences(of: "%%", with: "%")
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

  /// MC-432: after the computer's midnight the amount is the last day's, so it names that day.
  private func dayWord(_ value: MightyHomeSnapshot) -> String? {
    switch value.daysBehind(at: entry.now) {
    case 0: return nil
    case 1: return words("yesterday")
    default: return value.date.formatted(.dateTime.month(.abbreviated).day())
    }
  }

  private func summary(_ value: MightyHomeSnapshot) -> some View {
    let cost = value.showCost ? value.cost : nil
    let tokens = value.showTokens ? value.tokens : nil
    let day = dayWord(value)
    let costName = day.map { fill("cost_on", $0) } ?? words("cost")
    return VStack(alignment: .leading, spacing: 2) {
      Link(destination: usage) {
        VStack(alignment: .leading, spacing: 0) {
          let label = cost != nil ? costName : day ?? words("today")
          Text(simplified ? (day ?? words(cost != nil ? "cost_short" : "today_short")) : label)
            .foregroundStyle(.secondary).accessibilityLabel(label)
          if let cost {
            Text(money(cost)).font(.title2.bold())
              .accessibilityLabel("\(costName) \(money(cost))")
          } else if let tokens {
            HStack(alignment: .firstTextBaseline, spacing: 3) {
              Text(compact(tokens)).font(.title2.bold()).layoutPriority(1)
              if !simplified { Text(words("tokens")).foregroundStyle(.secondary) }
            }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("\(tokens.formatted()) \(words("tokens"))")
          } else {
            Text(words("unavailable")).font(.subheadline.bold())
          }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
      }
      activity(value)
      if (cost != nil || tokens != nil) && !(simplified && !large) {
        Link(destination: usage) {
          VStack(alignment: .leading, spacing: 1) {
            ForEach(value.models.indices, id: \.self) { index in
              let model = value.models[index]
              let amount = cost != nil ? model.cost.map(money) : nil
              HStack(spacing: 4) {
                Circle().fill(blue).frame(width: 5, height: 5).accessibilityHidden(true)
                Text(model.label).fontWeight(.semibold)
                Spacer(minLength: 2)
                Text(amount ?? compact(model.tokens)).foregroundStyle(.secondary).layoutPriority(1)
              }
              .accessibilityElement(children: .ignore)
              .accessibilityLabel("\(model.label) \(amount ?? "\(model.tokens.formatted()) \(words("tokens"))")")
            }
          }
          .contentShape(Rectangle())
        }
      }
    }
    .frame(maxWidth: .infinity, alignment: .leading)
  }

  private func activity(_ value: MightyHomeSnapshot) -> some View {
    // MC-432: the counts stay after the task list gives way; muted once they are older than the list.
    let recent = value.showTasks(at: entry.now)
    let running = value.active - value.needsAttention
    return Link(destination: all) {
      HStack(spacing: 4) {
        Text(words("tasks_tiny")).foregroundStyle(.secondary)
        Text(String(value.active)).fontWeight(.bold).foregroundStyle(recent ? Color.primary : Color.secondary)
        if value.needsAttention > 0 {
          Text(simplified ? String(value.needsAttention) : fill("waiting_tiny", String(value.needsAttention)))
            .fontWeight(.semibold).foregroundStyle(recent ? amber : Color.secondary)
        }
      }
      .frame(maxWidth: .infinity, alignment: .leading)
      .contentShape(Rectangle())
      .accessibilityElement(children: .ignore)
      .accessibilityLabel(
        words("active") + " \(value.active). \(words("running")) \(running). \(words("waiting")) \(value.needsAttention)"
          + (recent ? "" : ". " + fill("as_of", ago(value.updatedAt))))
    }
  }

  // Each limit keeps its own source and age. Limits are never combined across login profiles or computers.
  private func limits(_ value: MightyHomeSnapshot) -> some View {
    let rows = value.quotas
    return Link(destination: usage) {
      Group {
        if rows.isEmpty {
          // MC-436 (C2): with no limits the rings keep their place, empty and dashed, with the reason under each.
          let state = words(value.quotaState == .private ? "off" : value.quotaState == .unavailable ? "missing" : "expired")
          HStack(alignment: .top, spacing: 8) {
            ForEach(["5h", "7d"], id: \.self) { key in emptyRing(key, state: state) }
          }
          .accessibilityElement(children: .ignore)
          .accessibilityLabel(
            value.quotaState == .private ? words("share_hint") : words("used") + " · " + state)
        } else {
          HStack(alignment: .top, spacing: 8) {
            ForEach(rows.prefix(2).indices, id: \.self) { index in
              ring(rows[index])
            }
          }
        }
      }
      .contentShape(Rectangle())
    }
  }

  private func period(_ row: MightyHomeSnapshot.Quota) -> String {
    row.period == "5h" ? words("hours") : row.period == "7d" ? words("week") : row.period
  }

  /// A clock time when the limit resets within a day, otherwise the date.
  private func resetText(_ at: Int64) -> String {
    let date = Date(timeIntervalSince1970: Double(at) / 1_000)
    return at - entry.now < 20 * 3_600_000
      ? date.formatted(date: .omitted, time: .shortened)
      : date.formatted(.dateTime.month(.abbreviated).day())
  }

  private func ring(_ row: MightyHomeSnapshot.Quota) -> some View {
    let size: CGFloat = large ? 60 : 46
    let percent = Int(row.usedPercent.rounded())
    // MC-432: past its reset time the old percentage no longer holds; an old measurement is muted with its age.
    let reset = row.reset(at: entry.now)
    let old = !reset && entry.now >= row.staleAt
    let color: Color = reset || old ? .secondary : percent >= 80 ? amber : blue
    let measured = MightyHomeSnapshot.date(row.measuredAt)
    let note = reset ? words("reset_done") : old ? ago(row.measuredAt) : row.resetsAt.map { fill("resets", resetText($0)) }
    let name = "\(row.label) \(period(row))"
    return VStack(spacing: 2) {
      ZStack {
        Circle().stroke(Color.secondary.opacity(0.18), lineWidth: size / 10)
        Circle().trim(from: 0, to: reset ? 0 : min(1, max(0, row.usedPercent / 100)))
          .stroke(color.opacity(old ? 0.6 : 1), style: StrokeStyle(lineWidth: size / 10, lineCap: .round))
          .rotationEffect(.degrees(-90))
        Text(reset ? "—" : "\(percent)%").font(.system(size: size * 0.24, weight: .bold)).foregroundStyle(color)
      }
      .frame(width: size, height: size)
      Text(name).fontWeight(.semibold).frame(maxWidth: 84)
      if let note, !simplified {
        Text(note).foregroundStyle(.secondary).frame(maxWidth: 84)
      }
    }
    .accessibilityElement(children: .ignore)
    .accessibilityLabel(
      reset
        ? "\(name). \(note ?? "")"
        : old
          ? "\(name) \(words("used")) \(percent)% \(fill("as_of", note ?? "")). \(words("timestamp")) \(measured.formatted())"
          : "\(name) \(words("used")) \(percent)% \(words("usedshort")). \(note ?? ""). \(words("timestamp")) \(measured.formatted())")
  }

  /// MC-436: a ring with nothing to show: a dashed track, "–", the period and why it is empty.
  private func emptyRing(_ key: String, state: String) -> some View {
    let size: CGFloat = large ? 60 : 46
    return VStack(spacing: 2) {
      ZStack {
        Circle().stroke(Color.secondary.opacity(0.35), style: StrokeStyle(lineWidth: size / 14, dash: [3, 3]))
        Text(verbatim: "–").font(.system(size: size * 0.24, weight: .bold)).foregroundStyle(.secondary)
      }
      .frame(width: size, height: size)
      Text(words(key == "5h" ? "hours" : "week")).fontWeight(.semibold).frame(maxWidth: 84)
      if !simplified { Text(state).foregroundStyle(.secondary).frame(maxWidth: 84) }
    }
  }

  /// A fresh limit at 80% or more gets its own line on the large widget.
  private func limitAlert(_ value: MightyHomeSnapshot) -> String? {
    guard let row = value.quotas
      .filter({ entry.now < $0.staleAt && !$0.reset(at: entry.now) && $0.usedPercent >= 80 })
      .max(by: { $0.usedPercent < $1.usedPercent })
    else { return nil }
    let percent = String(Int(row.usedPercent.rounded()))
    guard let at = row.resetsAt else { return "\(row.label) \(period(row)) \(percent)%" }
    return fill("limit_alert", row.label, period(row), percent, resetText(at))
  }

  /**
   * The last seven days' cost, today highlighted. Bar heights are relative to the week's largest day. MC-432: after the
   * computer's midnight the days move left and the days not seen yet (today last) are dashed outlines.
   */
  @ViewBuilder
  private func week(_ value: MightyHomeSnapshot) -> some View {
    let behind = value.daysBehind(at: entry.now)
    if let days = value.week, value.showCost, behind < days.count {
      let known = Array(days.dropFirst(behind))
      let top = max(known.max() ?? 0, 0.01)
      let slots = MightyHomeSnapshot.weekDays
      Link(destination: usage) {
        VStack(alignment: .leading, spacing: 3) {
          Text(words("week_cost")).foregroundStyle(.secondary)
          HStack(alignment: .bottom, spacing: 4) {
            ForEach(0..<slots, id: \.self) { index in
              if index < known.count {
                RoundedRectangle(cornerRadius: 2)
                  .fill(behind == 0 && index == known.count - 1 ? blue : Color.secondary.opacity(0.35))
                  .frame(height: max(2, 24 * known[index] / top))
                  .frame(maxWidth: .infinity)
              } else {
                RoundedRectangle(cornerRadius: 2)
                  .strokeBorder(Color.secondary.opacity(0.6), style: StrokeStyle(lineWidth: 1, dash: [2, 2]))
                  .frame(height: 24)
                  .frame(maxWidth: .infinity)
              }
            }
          }
          .frame(height: 24, alignment: .bottom)
        }
        .padding(.top, 6)
        .contentShape(Rectangle())
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(
          words("week_cost") + ". "
            + (0..<slots).map { index in
              let amount = index < known.count ? money(known[index]) : words("unavailable")
              return index == slots - 1 ? "\(words("today_bar")) \(amount)" : amount
            }
            .joined(separator: ", "))
      }
    }
  }

  private func taskList(_ value: MightyHomeSnapshot) -> some View {
    let available = value.showTasks(at: entry.now)
    // MC-431: the alert line and the week chart take a row, so the large widget lists three.
    let rows = available ? Array(value.tasks.prefix(fewerRows ? 2 : 3)) : []
    // MC-436: the rows come first, straight under the divider; "+N more" follows the last row.
    return VStack(spacing: 0) {
      if rows.isEmpty {
        // MC-567: tasks known only by their number are up to date too; only an old list asks for a refresh.
        empty(
          !available ? words("refresh") : value.active == 0 ? words("idle") : String(format: words("unlisted"), String(value.active)),
          icon: "tray")
      } else {
        let titles = fallbackTitles(rows)
        ForEach(rows.indices, id: \.self) { index in
          if index > 0 { Divider() }
          let task = rows[index]
          let status = words(task.waiting ? "waiting" : "running")
          let color = task.waiting ? amber : blue
          Link(destination: URL(string: "mightycode://glance?task=\(task.key)") ?? all) {
            HStack(spacing: 7) {
              Image(systemName: task.waiting ? "exclamationmark.circle" : "arrow.triangle.2.circlepath")
                .foregroundStyle(color).frame(width: 24, height: 24)
                .background(color.opacity(0.11), in: RoundedRectangle(cornerRadius: 7)).accessibilityHidden(true)
              VStack(alignment: .leading, spacing: 1) {
                Text(task.title ?? titles[index]).font(.footnote.weight(.semibold))
                if let host = task.host { Text(host).foregroundStyle(.secondary) }
              }
              Spacer(minLength: 1)
              Text(status).foregroundStyle(color).layoutPriority(1)
            }
            .frame(maxWidth: .infinity, minHeight: 30, maxHeight: 52).contentShape(Rectangle())
          }
        }
        if value.active > rows.count {
          Link(destination: all) {
            Text(String(format: words("more"), String(value.active - rows.count))).fontWeight(.bold).foregroundStyle(blue)
              .frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
          }
          .padding(.top, 4)
        }
      }
    }
    .padding(.top, 4)
  }

  // MC-430: a hidden title reads "Chat 1", "Bot 1" or "Loop 1", numbered within its kind, instead of "Task 1".
  private func fallbackTitles(_ rows: [MightyHomeSnapshot.TaskRow]) -> [String] {
    var seen: [String: Int] = [:]
    return rows.map { row in
      let kind = row.kind ?? ""
      let number = (seen[kind] ?? 0) + 1
      seen[kind] = number
      let key = ["session": "kind_session", "bot": "kind_bot", "loop": "kind_loop"][kind] ?? "task"
      return "\(words(key)) \(number)"
    }
  }
}
