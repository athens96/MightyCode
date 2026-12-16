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
          Spacer(minLength: 3)
          HStack(spacing: 10) {
            activity(snapshot)
            Divider().frame(height: 32)
            today(snapshot)
          }
          Spacer(minLength: 3)
          Divider()
          Spacer(minLength: 3)
          usageRows(snapshot)
          if large {
            Spacer(minLength: 5)
            Divider()
            taskList(snapshot)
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

  private func activity(_ value: MightyHomeSnapshot) -> some View {
    Link(destination: all) {
      VStack(alignment: .leading, spacing: 1) {
        Text(words(simplified ? "active_short" : "active")).foregroundStyle(.secondary)
          .accessibilityLabel(words("active"))
        if value.showTasks(at: entry.now) {
          HStack(spacing: 7) {
            Text(String(value.active)).font(.title2.bold()).layoutPriority(1)
            VStack(alignment: .leading, spacing: 0) {
              Text("\(words("running")) \(value.active - value.needsAttention)").foregroundStyle(.secondary)
              Text("\(words("waiting")) \(value.needsAttention)")
                .foregroundStyle(value.needsAttention > 0 ? amber : .secondary).fontWeight(.semibold)
            }
          }
        } else {
          Text(words("unavailable")).font(.subheadline.bold())
        }
      }
      .frame(maxWidth: .infinity, alignment: .leading)
      .contentShape(Rectangle())
    }
  }

  private func compact(_ number: Int64) -> String {
    number.formatted(.number.notation(.compactName).precision(.fractionLength(0...1)))
  }

  private func today(_ value: MightyHomeSnapshot) -> some View {
    Link(destination: usage) {
      VStack(alignment: .leading, spacing: 1) {
        let hasToday = value.showTokens(at: entry.now)
        let label = words("today") + (hasToday ? " · \(words("models")) \(value.modelCount)" : "")
        let short = words("today_short") + (hasToday ? " · " + words("tokens") : "")
        Text(simplified ? short : label)
          .foregroundStyle(.secondary)
          .accessibilityLabel(label)
        if let amount = value.tokens, hasToday {
          HStack(alignment: .firstTextBaseline, spacing: 3) {
            Text(compact(amount)).font(.title2.bold()).layoutPriority(1)
            if !simplified { Text(words("tokens")).foregroundStyle(.secondary) }
          }
          .accessibilityElement(children: .ignore)
          .accessibilityLabel("\(amount.formatted()) \(words("tokens"))")
        } else {
          Text(words(value.tokens == nil ? "unavailable" : "expired")).font(.subheadline.bold())
        }
      }
      .frame(maxWidth: .infinity, alignment: .leading)
      .contentShape(Rectangle())
    }
  }

  // Quotas have their own labels. A token row never implies a matching account or provider.
  private func usageRows(_ value: MightyHomeSnapshot) -> some View {
    Link(destination: usage) {
      VStack(alignment: .leading, spacing: 3) {
        if value.showTokens(at: entry.now) && !value.models.isEmpty && (!simplified || large) {
          HStack(spacing: 12) {
            ForEach(value.models.indices, id: \.self) { index in
              let model = value.models[index]
              HStack(spacing: 3) {
                Text(model.label).fontWeight(.semibold)
                Spacer(minLength: 0)
                Text(compact(model.tokens)).foregroundStyle(.secondary).layoutPriority(1)
              }
              .frame(maxWidth: .infinity)
              .accessibilityElement(children: .ignore)
              .accessibilityLabel("\(model.label) \(model.tokens.formatted()) \(words("tokens"))")
            }
          }
        }
        let rows = value.visibleQuotas(at: entry.now)
        if rows.isEmpty {
          // MC-430: limits the computer does not share say where to turn them on, not just "not shared".
          if value.quotaState == .private {
            Text(words("share_hint")).foregroundStyle(.secondary).lineLimit(2)
          } else {
            Text(words("used") + " · " + words(value.quotaState == .unavailable ? "missing" : "expired"))
              .foregroundStyle(.secondary)
          }
        } else {
          HStack(spacing: 12) {
            ForEach(rows.indices, id: \.self) { index in
              quota(rows[index])
            }
          }
        }
      }
      .frame(maxWidth: .infinity, alignment: .leading)
      .contentShape(Rectangle())
    }
  }

  private func quota(_ row: MightyHomeSnapshot.Quota) -> some View {
    let period = row.period == "5h" ? words("hours") : row.period == "7d" ? words("week") : row.period
    let percent = Int(row.usedPercent.rounded())
    let stale = entry.now >= row.staleAt
    let color = percent >= 80 || stale ? amber : blue
    let marker = words(stale ? "stale" : "usedshort")
    let measured = Date(timeIntervalSince1970: Double(row.measuredAt) / 1_000)
    return VStack(alignment: .leading, spacing: 3) {
      // Keep the provider and the period visible when a large clock or stale label takes more room.
      ViewThatFits(in: .horizontal) {
        HStack(spacing: 3) {
          Text(row.label).fontWeight(.semibold)
          Text(period).foregroundStyle(.secondary)
          Spacer(minLength: 0)
          Text("\(percent)% \(marker)").fontWeight(.bold).foregroundStyle(color)
        }
        HStack(spacing: 3) {
          Text(row.label).fontWeight(.semibold)
          Text(row.period).foregroundStyle(.secondary).layoutPriority(1)
          Spacer(minLength: 0)
          if stale { Image(systemName: "clock").foregroundStyle(color) }
          Text("\(percent)%").fontWeight(.bold).foregroundStyle(color).layoutPriority(2)
        }
      }
      GeometryReader { geo in
        Capsule().fill(Color.secondary.opacity(0.18))
          .overlay(alignment: .leading) {
            Capsule().fill(color).frame(width: geo.size.width * row.usedPercent / 100)
          }
      }.frame(height: 4)
    }
    .frame(maxWidth: .infinity)
    .accessibilityElement(children: .ignore)
    .accessibilityLabel("\(row.label) \(period) \(words("used")) \(percent)% \(marker), \(words("timestamp")) \(measured.formatted())")
  }

  private func taskList(_ value: MightyHomeSnapshot) -> some View {
    let available = value.showTasks(at: entry.now)
    // MC-430: the large widget lists four rows (five no longer fit beside two-line limits), so it leaves no empty half.
    let rows = available ? Array(value.tasks.prefix(simplified ? 2 : 4)) : []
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
