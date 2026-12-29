import Charts
import LuminaCore
import SwiftUI

struct ActivityView: View {
    @Environment(Store.self) var s
    @State var metric = "Tasks"
    var body: some View {
        @Bindable var s = s
        VStack(alignment: .leading, spacing: 24) {
            switch s.page {
            case "Focus":
                ViewThatFits(in: .horizontal) {
                    HStack(alignment: .top, spacing: 28) {
                        FocusCard().frame(width: 310)
                        focusOptions.frame(minWidth: 240)
                    }
                    VStack(alignment: .leading, spacing: 20) {
                        FocusCard()
                        focusOptions
                    }
                }
                Kicker("Session history")
                if s.history.isEmpty {
                    Text("Your focus sessions will appear here.").foregroundStyle(Color.tone("muted"))
                }
                ForEach(s.history) { h in
                    HStack {
                        Image(systemName: "timer")
                        Text(h.kind.replacingOccurrences(of: "_", with: " ").capitalized)
                        Text(h.status.capitalized).foregroundStyle(Color.tone("muted"))
                        Spacer()
                        Text(
                            instant(h.started_at)?.formatted(
                                Date.FormatStyle(date: .abbreviated, time: .shortened, timeZone: s.zone)) ?? "")
                        Text(clock(h.duration_seconds - h.remaining_seconds)).monospacedDigit()
                    }
                    Divider()
                }
            case "Journal":
                HStack {
                    Image(systemName: "magnifyingglass")
                    TextField("Search entries and tags", text: $s.search).textFieldStyle(.plain)
                    Spacer()
                    Button("New entry") { s.panel = .journal(nil) }.buttonStyle(Primary())
                }
                MoodPicker().frame(maxWidth: 400)
                let entries = s.entries.filter {
                    s.search.isEmpty
                        || ([$0.body] + $0.tags).joined(separator: " ").localizedCaseInsensitiveContains(s.search)
                }
                if entries.isEmpty {
                    Text(s.entries.isEmpty ? "Your journal is ready for its first entry." : "No matching entries.")
                        .font(.system(size: 22, design: .serif))
                }
                ForEach(entries) { e in
                    VStack(alignment: .leading, spacing: 10) {
                        HStack {
                            Kicker(
                                instant(e.created_at)?.formatted(
                                    Date.FormatStyle(date: .abbreviated, time: .shortened, timeZone: s.zone))
                                    ?? "Entry")
                            Spacer()
                            Button("Edit") { s.panel = .journal(e) }
                        }
                        Text(
                            (try? AttributedString(
                                markdown: e.body,
                                options: .init(interpretedSyntax: .inlineOnlyPreservingWhitespace)))
                                ?? AttributedString(e.body)
                        ).font(.system(size: 18, design: .serif)).textSelection(.enabled)
                        Text(e.tags.map { "#" + $0 }.joined(separator: "   ")).foregroundStyle(
                            Color.tone("accent"))
                        Divider()
                    }
                }
            default:
                HStack {
                    Kicker("Last 30 days")
                    Spacer()
                    Picker("Metric", selection: $metric) {
                        ForEach(["Tasks", "Focus minutes", "Mood"], id: \.self) { Text($0) }
                    }.pickerStyle(.segmented).fixedSize()
                }
                let sum = s.days.reduce(0) { $0 + $1.completed }
                let minutes = s.days.reduce(0) { $0 + $1.focus_seconds } / 60
                Text("\(sum) tasks completed").font(.system(size: 35, design: .serif))
                Text("\(minutes) minutes in focus · \(s.days.reduce(0){$0+$1.sessions}) sessions").foregroundStyle(
                    Color.tone("muted"))
                Chart(s.days, id: \.date) { day in
                    if let value =
                        (metric == "Mood" ? day.mood : metric == "Tasks" ? day.completed : day.focus_seconds / 60)
                    {
                        BarMark(x: .value("Date", String(day.date.suffix(5))), y: .value(metric, value))
                            .foregroundStyle(Color.tone("accent")).cornerRadius(3)
                    }
                }.chartXAxis {
                    AxisMarks(
                        values: s.days.enumerated().compactMap {
                            $0.offset % 5 == 0 ? String($0.element.date.suffix(5)) : nil
                        })
                }.frame(height: 230)
            }
        }
    }
    var focusOptions: some View {
        @Bindable var s = s
        return VStack(alignment: .leading, spacing: 16) {
            Kicker("Session settings")
            Picker("Interval", selection: $s.focusKind) {
                Text("Focus").tag("work")
                Text("Short break").tag("short_break")
                Text("Long break").tag("long_break")
            }.disabled(s.live != nil)
            Picker("Task", selection: $s.focusTask) {
                Text("Unlinked").tag(String?.none)
                ForEach(s.tasks.filter { !$0.completed }) { Text($0.title).tag(Optional($0.id)) }
            }.disabled(s.live != nil)
            Button("Edit presets…") { s.panel = .presets }.disabled(s.focus == nil)
            if s.live != nil {
                HStack {
                    ForEach(["complete", "skip", "reset", "cancel"], id: \.self) { action in
                        Button(action.capitalized) { s.timer(action) }.disabled(s.busy)
                    }
                }
            }
        }
    }
}
struct PresetsView: View {
    @Environment(Store.self) var s
    @State var settings = FocusSettings(presets: [], selected: 0, version: 0)
    var body: some View {
        EditorFrame(title: "Focus presets") {
            Picker("Active preset", selection: $settings.selected) {
                ForEach(settings.presets.indices, id: \.self) { i in Text(settings.presets[i].name).tag(i) }
            }
            ForEach(settings.presets.indices, id: \.self) { i in
                Section {
                    TextField("Name", text: $settings.presets[i].name)
                    TextField("Focus (seconds)", value: $settings.presets[i].work_seconds, format: .number)
                    TextField("Short break (seconds)", value: $settings.presets[i].short_seconds, format: .number)
                    TextField("Long break (seconds)", value: $settings.presets[i].long_seconds, format: .number)
                    Button("Remove preset", role: .destructive) {
                        settings.presets.remove(at: i)
                        if settings.selected >= i { settings.selected = max(0, settings.selected - 1) }
                    }.disabled(settings.presets.count < 2)
                    Stepper(
                        "Long break every \(settings.presets[i].interval) sessions",
                        value: $settings.presets[i].interval, in: 1...16)
                }
            }
            Button("Reload latest") {
                Task {
                    await s.refresh()
                    if let f = s.focus { settings = f.settings }
                }
            }
            HStack {
                Button("Add preset") {
                    settings.presets.append(
                        .init(
                            interval: 4, long_seconds: 900, name: "New preset", short_seconds: 300,
                            work_seconds: 1500))
                }
                Spacer()
                Button("Save") {
                    s.perform {
                        s.apply(try await s.api.savePresets(settings))
                        s.panel = nil
                    }
                }
            }
        }.task { if let f = s.focus { settings = f.settings } }
    }
}
