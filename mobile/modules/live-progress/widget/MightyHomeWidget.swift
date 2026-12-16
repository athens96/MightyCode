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
  private var simplified: Bool { typeSize >= .xxLarge }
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
        Text(range + " " + words("connected"))
          .foregroundStyle(snapshot.connected < snapshot.totalHosts ? amber : .secondary)
          .accessibilityLabel(words("scope") + " " + range + " " + words("connected"))
        if snapshot.updatedAt > 0 {
          if isStale { Text(words("stale")).foregroundStyle(amber) }
          Text(snapshot.date, style: .time).foregroundStyle(.secondary)
            .accessibilityLabel(words("checked") + " " + snapshot.date.formatted(date: .abbreviated, time: .shortened))
            .layoutPriority(1)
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

  private func summary(_ value: MightyHomeSnapshot) -> some View {
    let cost = value.showCost(at: entry.now) ? value.cost : nil
    let tokens = value.showTokens(at: entry.now) ? value.tokens : nil
    return VStack(alignment: .leading, spacing: 2) {
      Link(destination: usage) {
        VStack(alignment: .leading, spacing: 0) {
          let label = words(cost != nil ? "cost" : "today")
          Text(simplified ? words(cost != nil ? "cost_short" : "today_short") : label)
            .foregroundStyle(.secondary).accessibilityLabel(label)
          if let cost {
            Text(money(cost)).font(.title2.bold())
              .accessibilityLabel("\(words("cost")) \(money(cost))")
          } else if let tokens {
            HStack(alignment: .firstTextBaseline, spacing: 3) {
              Text(compact(tokens)).font(.title2.bold()).layoutPriority(1)
              if !simplified { Text(words("tokens")).foregroundStyle(.secondary) }
            }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("\(tokens.formatted()) \(words("tokens"))")
          } else {
            Text(words(value.tokens == nil && value.cost == nil ? "unavailable" : "expired")).font(.subheadline.bold())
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
    let show = value.showTasks(at: entry.now)
    let running = value.active - value.needsAttention
    return Link(destination: all) {
      HStack(spacing: 4) {
        Text(words("tasks_tiny")).foregroundStyle(.secondary)
        Text(show ? String(value.active) : words("unavailable")).fontWeight(.bold)
        if show, value.needsAttention > 0 {
          Text(simplified ? String(value.needsAttention) : fill("waiting_tiny", String(value.needsAttention)))
            .fontWeight(.semibold).foregroundStyle(amber)
        }
      }
      .frame(maxWidth: .infinity, alignment: .leading)
      .contentShape(Rectangle())
      .accessibilityElement(children: .ignore)
      .accessibilityLabel(
        words("active") + " " + (show
          ? "\(value.active). \(words("running")) \(running). \(words("waiting")) \(value.needsAttention)"
          : words("unavailable")))
    }
  }

  // Each limit keeps its own source and age. Limits are never combined across login profiles or computers.
  private func limits(_ value: MightyHomeSnapshot) -> some View {
    let rows = value.visibleQuotas(at: entry.now)
    return Link(destination: usage) {
      Group {
        if rows.isEmpty {
          // MC-430: limits the computer does not share say where to turn them on, not just "not shared".
          Text(value.quotaState == .private
            ? words("share_hint")
            : words("used") + " · " + words(value.quotaState == .unavailable ? "missing" : "expired"))
            .foregroundStyle(.secondary).lineLimit(3).frame(maxWidth: 130, alignment: .leading)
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
    let stale = entry.now >= row.staleAt
    let color = percent >= 80 || stale ? amber : blue
    let marker = words(stale ? "stale" : "usedshort")
    let measured = Date(timeIntervalSince1970: Double(row.measuredAt) / 1_000)
    let reset = row.resetsAt.map { fill("resets", resetText($0)) }
    return VStack(spacing: 2) {
      ZStack {
        Circle().stroke(Color.secondary.opacity(0.18), lineWidth: size / 10)
        Circle().trim(from: 0, to: min(1, max(0, row.usedPercent / 100)))
          .stroke(color, style: StrokeStyle(lineWidth: size / 10, lineCap: .round))
          .rotationEffect(.degrees(-90))
        Text("\(percent)%").font(.system(size: size * 0.24, weight: .bold)).foregroundStyle(color)
      }
      .frame(width: size, height: size)
      Text("\(row.label) \(period(row))").fontWeight(.semibold).frame(maxWidth: 84)
      if let reset, !simplified {
        Text(reset).foregroundStyle(stale ? amber : .secondary).frame(maxWidth: 84)
      }
    }
    .accessibilityElement(children: .ignore)
    .accessibilityLabel(
      "\(row.label) \(period(row)) \(words("used")) \(percent)% \(marker). \(reset ?? ""). \(words("timestamp")) \(measured.formatted())")
  }

  /// A fresh limit at 80% or more gets its own line on the large widget.
  private func limitAlert(_ value: MightyHomeSnapshot) -> String? {
    guard let row = value.visibleQuotas(at: entry.now)
      .filter({ entry.now < $0.staleAt && $0.usedPercent >= 80 })
      .max(by: { $0.usedPercent < $1.usedPercent })
    else { return nil }
    let percent = String(Int(row.usedPercent.rounded()))
    guard let at = row.resetsAt else { return "\(row.label) \(period(row)) \(percent)%" }
    return fill("limit_alert", row.label, period(row), percent, resetText(at))
  }

  /// The last seven days' cost, today highlighted. Bar heights are relative to the week's largest day.
  @ViewBuilder
  private func week(_ value: MightyHomeSnapshot) -> some View {
    if let days = value.week, value.showCost(at: entry.now) {
      let top = max(days.max() ?? 0, 0.01)
      Link(destination: usage) {
        VStack(alignment: .leading, spacing: 3) {
          Text(words("week_cost")).foregroundStyle(.secondary)
          HStack(alignment: .bottom, spacing: 4) {
            ForEach(days.indices, id: \.self) { index in
              RoundedRectangle(cornerRadius: 2)
                .fill(index == days.count - 1 ? blue : Color.secondary.opacity(0.35))
                .frame(height: max(2, 24 * days[index] / top))
                .frame(maxWidth: .infinity)
            }
          }
          .frame(height: 24, alignment: .bottom)
        }
        .padding(.top, 6)
        .contentShape(Rectangle())
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(
          words("week_cost") + ". "
            + days.indices.map { $0 == days.count - 1 ? "\(words("today_bar")) \(money(days[$0]))" : money(days[$0]) }
              .joined(separator: ", "))
      }
    }
  }

  private func taskList(_ value: MightyHomeSnapshot) -> some View {
    let available = value.showTasks(at: entry.now)
    // MC-431: the alert line and the week chart take a row, so the large widget lists three.
    let rows = available ? Array(value.tasks.prefix(simplified ? 2 : 3)) : []
    return VStack(spacing: 0) {
      Link(destination: all) {
        HStack {
          Label(words("list"), systemImage: "list.bullet").fontWeight(.semibold)
          Spacer()
          if available, value.active > rows.count {
            Text(String(format: words("more"), String(value.active - rows.count))).foregroundStyle(blue)
          }
        }.contentShape(Rectangle())
      }
      .padding(.vertical, 6)
      if rows.isEmpty {
        empty(words(available && value.active == 0 ? "idle" : "refresh"), icon: "tray")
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
      }
    }.frame(maxHeight: .infinity, alignment: .top)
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
