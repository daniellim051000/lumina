import LuminaCore
import SwiftUI

enum AppEndpoint {
    static func resolve(_ setting: String?, release: Bool) -> URL? {
        let value = setting?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        if value.isEmpty && !release { return URL(string: "http://localhost:5150/api/v1") }
        guard let parts = URLComponents(string: value),
            let host = parts.host?.lowercased(), !host.isEmpty,
            parts.user == nil, parts.password == nil, parts.query == nil, parts.fragment == nil,
            parts.path == "/api/v1"
        else { return nil }
        let name = host.trimmingCharacters(in: CharacterSet(charactersIn: ".[]"))
        let local =
            ["localhost", "0.0.0.0", "::", "::1"].contains(name) || name.hasSuffix(".localhost")
            || name.hasPrefix("127.")
        if release && local { return nil }
        guard parts.scheme == "https" || (!release && local && parts.scheme == "http") else { return nil }
        return parts.url
    }
    static var current: URL? {
        #if SWIFT_PACKAGE
            let setting = ProcessInfo.processInfo.environment["LUMINA_API_URL"]
        #else
            let setting = Bundle.main.object(forInfoDictionaryKey: "LuminaAPI") as? String
        #endif
        #if DEBUG
            return resolve(setting, release: false)
        #else
            return resolve(setting, release: true)
        #endif
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.regular)
        NSApp.activate(ignoringOtherApps: true)
    }
}
@main struct LuminaApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) var delegate
    @State private var store = Store()
    private let endpoint = AppEndpoint.current
    @Environment(\.openWindow) var openWindow
    var body: some Scene {
        Window("Lumina", id: "planner") {
            Group {
                if let endpoint {
                    Shell().environment(store).preferredColorScheme(store.scheme)
                        .onAppear {
                            if store.api.base != endpoint { store.api = API(base: endpoint) }
                            store.startSync()
                        }
                } else {
                    ContentUnavailableView(
                        "Service address unavailable", systemImage: "network.slash",
                        description: Text(
                            "This build needs a hosted HTTPS API address. Contact your beta organizer for an updated build."
                        ))
                }
            }.frame(minWidth: 560, minHeight: 480)
                .onOpenURL { url in
                    guard let fragment = url.fragment else { return }
                    let parts = fragment.split(separator: "=", maxSplits: 1)
                    guard parts.count == 2,
                        let action = [
                            "invite": "Register", "verify": "Verify email", "reset": "Reset password",
                        ][
                            String(parts[0])]
                    else { return }
                    store.code = String(parts[1]).removingPercentEncoding ?? String(parts[1])
                    if store.user != nil && parts[0] == "invite" {
                        store.panel = .invites
                    } else if store.user != nil && parts[0] == "verify" {
                        store.panel = .verify
                    } else {
                        store.auth = action
                    }
                }
                .toolbar {
                    if store.user != nil {
                        ToolbarItem {
                            Button {
                                Task { await store.refresh() }
                            } label: {
                                Label("Refresh", systemImage: "arrow.clockwise")
                            }.disabled(store.busy)
                        }
                    }
                }
        }.defaultSize(width: 1280, height: 840)
            .commands {
                CommandGroup(replacing: .newItem) {
                    Button("Quick capture") { capture() }.keyboardShortcut("n").disabled(store.user == nil)
                }
                CommandMenu("Journal") {
                    Button("New journal page") {
                        store.navigate("Journal")
                        store.journal.new()
                    }.keyboardShortcut("n", modifiers: [.command, .shift]).disabled(
                        store.user == nil || store.panel != nil)
                    Button("Import Markdown…") {
                        store.navigate("Journal")
                        store.journal.importPage()
                    }.disabled(store.user == nil || store.panel != nil)
                    if store.page == "Journal", let sheet = store.journal.current {
                        Button("Save page") { Task { await sheet.save() } }
                            .keyboardShortcut("s").disabled(
                                !sheet.dirty || sheet.conflict || sheet.saving || store.panel != nil)
                        Button("Duplicate page") { sheet.duplicate() }.disabled(
                            store.panel != nil || sheet.previewing)
                        Button("Export Markdown…") { sheet.download("md") }.disabled(
                            !sheet.settled || store.panel != nil)
                    }
                }
                CommandMenu("Navigate") {
                    ForEach(Array(sections.enumerated()), id: \.offset) { i, item in
                        Button(item.0) { store.navigate(item.0) }.keyboardShortcut(
                            KeyEquivalent(Character(String(i + 1)))
                        ).disabled(store.user == nil || store.panel != nil)
                    }
                    Button("Preferences…") { store.panel = .account }.keyboardShortcut(",").disabled(
                        store.user == nil)
                }
            }
        MenuBarExtra {
            if store.user != nil {
                TimelineView(.periodic(from: .now, by: 1)) { t in Text(clock(store.remaining(t.date))) }
                Button(
                    store.live == nil ? "Start focus" : store.live?.status == "paused" ? "Resume" : "Pause"
                ) {
                    store.timer(store.live?.status == "paused" ? "resume" : "pause")
                }.disabled(store.busy)
                Button("Quick capture…") { capture() }
            }
            Button("Open Lumina") {
                openWindow(id: "planner")
                NSApp.activate(ignoringOtherApps: true)
            }
            Divider()
            Button("Quit Lumina") { NSApp.terminate(nil) }
        } label: {
            if store.live != nil {
                TimelineView(.periodic(from: .now, by: 1)) { t in
                    Text(clock(store.remaining(t.date))).monospacedDigit()
                }
            } else {
                Image(systemName: "sun.horizon").accessibilityLabel("Lumina")
            }
        }
    }
    func capture() {
        openWindow(id: "planner")
        NSApp.activate(ignoringOtherApps: true)
        store.panel = .task(nil)
    }
}
let sections = [
    ("Today", "sun.max"), ("Inbox", "tray"), ("Upcoming", "calendar"), ("Focus", "timer"),
    ("Journal", "book"),
    ("Insights", "chart.bar"),
]
func clock(_ seconds: Int) -> String { String(format: "%02d:%02d", seconds / 60, seconds % 60) }

struct Shell: View {
    @Environment(Store.self) var s
    @State var compactMenu = false
    var body: some View {
        @Bindable var s = s
        GeometryReader { g in
            VStack(spacing: 0) {
                if s.loading {
                    ProgressView("Opening Lumina").frame(maxWidth: .infinity, maxHeight: .infinity)
                } else if s.user == nil && s.api.token != nil {
                    ContentUnavailableView("Waiting for a connection", systemImage: "wifi.slash")
                } else if s.user == nil {
                    LoginView()
                } else {
                    HStack(spacing: 0) {
                        if g.size.width >= 900 && !s.journal.focusMode {
                            Sidebar().frame(width: 226)
                            Divider()
                        }
                        VStack(alignment: .leading, spacing: 0) {
                            if g.size.width < 900 && !s.journal.focusMode {
                                Button {
                                    compactMenu.toggle()
                                } label: {
                                    Label("Workspace", systemImage: "sidebar.left")
                                }.padding().popover(isPresented: $compactMenu) {
                                    Sidebar().frame(width: 215, height: 560).onChange(of: s.page) {
                                        compactMenu = false
                                    }.onChange(of: s.panel?.id) { compactMenu = false }
                                }
                            }
                            if s.page == "Journal" {
                                JournalWorkspace(book: s.journal)
                            } else {
                                ScrollView {
                                    VStack(alignment: .leading, spacing: 26) {
                                        header
                                        if !s.loaded && s.syncError.isEmpty {
                                            ProgressView("Loading workspace")
                                        } else if ["Focus", "Insights"].contains(s.page) {
                                            ActivityView()
                                        } else if g.size.width >= 1060 && s.page == "Today" {
                                            HStack(alignment: .top, spacing: 32) {
                                                TaskList()
                                                Rail().frame(width: min(335, g.size.width * 0.26))
                                            }
                                        } else {
                                            TaskList()
                                            if s.page == "Today" { Rail() }
                                        }
                                    }.padding(.horizontal, g.size.width > 1050 ? 38 : 24).padding(
                                        .vertical, 34
                                    ).frame(
                                        maxWidth: 1500)
                                }
                            }
                        }
                    }
                }
                Banner()
            }
        }.background(Color.tone("canvas")).foregroundStyle(Color.tone("ink")).tint(Color.tone("accent"))
            .sheet(item: $s.panel) { panel in
                VStack(spacing: 0) {
                    switch panel {
                    case .task(let t): TaskEditor(original: t)
                    case .account: AccountView()
                    case .verify: VerifyAddress()
                    case .project(let p): ProjectEditor(project: p)
                    case .presets: PresetsView()
                    case .invites: InvitesView()
                    }
                    Banner()
                }.environment(s).frame(
                    minWidth: 490, idealWidth: 540, maxWidth: 650, minHeight: 320, idealHeight: 560,
                    maxHeight: 680
                )
                .preferredColorScheme(s.scheme).tint(Color.tone("accent"))
            }
    }
    var header: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Image(systemName: "sun.horizon")
                Kicker(s.now.formatted(Date.FormatStyle(date: .complete, time: .omitted, timeZone: s.zone)))
            }.foregroundStyle(Color.tone("muted"))
            HStack {
                Text(s.project?.name ?? s.page).font(.system(size: 48, weight: .medium, design: .serif))
                    .tracking(
                        -2)
                Spacer()
                if let p = s.project { Button("Manage project") { s.panel = .project(p) } }
            }
            Divider().padding(.top, 10)
        }
    }
}
struct Banner: View {
    @Environment(Store.self) var s
    var body: some View {
        let msg = !s.error.isEmpty ? s.error : !s.syncError.isEmpty ? s.syncError : s.notice
        if !msg.isEmpty {
            HStack {
                Image(systemName: s.notice == msg ? "checkmark.circle" : "exclamationmark.circle")
                Text(msg)
                Spacer()
                if !s.syncError.isEmpty { Button("Retry") { Task { await s.refresh() } } }
                if !s.error.isEmpty || !s.notice.isEmpty {
                    Button("Dismiss") {
                        s.error = ""
                        s.notice = ""
                    }
                }
            }.padding(12).background(Color.tone("selected"))
        }
    }
}
struct Sidebar: View {
    @Environment(Store.self) var s
    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Brand(size: 32).padding(.top, 28).padding(.bottom, 28).padding(.leading, 8)
            Button {
                s.panel = .task(nil)
            } label: {
                HStack {
                    Image(systemName: "plus")
                    Text("Quick capture")
                    Spacer()
                    Text("⌘ N").foregroundStyle(Color.tone("muted")).font(.caption)
                }.padding(10)
                    .background(Color.tone("surface"), in: RoundedRectangle(cornerRadius: 8)).overlay(
                        RoundedRectangle(cornerRadius: 8).stroke(Color.tone("line")))
            }.buttonStyle(.plain)
            ScrollView {
                VStack(alignment: .leading, spacing: 3) {
                    Kicker("Workspace").padding(.leading, 10).padding(.vertical, 14)
                    ForEach(sections, id: \.0) { item in nav(item.0, item.0, item.1) }
                    HStack {
                        Kicker("Projects")
                        Spacer()
                        Button {
                            s.panel = .project(nil)
                        } label: {
                            Image(systemName: "plus")
                        }.buttonStyle(.plain).help("Create project")
                    }.padding(.horizontal, 10).padding(.top, 28).padding(.bottom, 8)
                    ForEach(s.projects) { p in nav(p.id, p.name, "square.dashed", Color(hex: p.color)) }
                }
            }.padding(.top, 14)
            Divider()
            Button {
                s.panel = .account
            } label: {
                HStack {
                    if let avatar = s.avatar {
                        Image(nsImage: avatar).resizable().scaledToFill().frame(width: 32, height: 32)
                            .clipShape(
                                Circle())
                    } else {
                        Text(String(s.user?.name.prefix(1) ?? "")).bold().frame(width: 32, height: 32)
                            .background(
                                Color.tone("selected"), in: Circle())
                    }
                    VStack(alignment: .leading) {
                        Text(s.user?.name ?? "").bold()
                        Text("Preferences").font(.caption).foregroundStyle(Color.tone("muted"))
                    }
                    Spacer()
                    Image(systemName: "chevron.up.chevron.down").font(.caption2)
                }.padding(.vertical, 16)
            }.buttonStyle(.plain)
        }.padding(.horizontal, 15).background(Color.tone("sidebar"))
    }
    func nav(_ id: String, _ title: String, _ icon: String, _ color: Color? = nil) -> some View {
        Button {
            s.navigate(id)
        } label: {
            HStack(spacing: 12) {
                Image(systemName: icon).frame(width: 18).foregroundStyle(
                    color ?? (s.page == id ? Color.tone("accent") : .tone("muted")))
                Text(title).lineLimit(1).minimumScaleFactor(0.9).help(title)
                Spacer(minLength: 0)
                if id == "Today" { Text("\(s.todayCount)").font(.caption.monospacedDigit()) }
            }.padding(.horizontal, 11).frame(height: 36).background(
                s.page == id ? Color.tone("selected") : .clear, in: RoundedRectangle(cornerRadius: 7))
        }.buttonStyle(.plain)
    }
}
