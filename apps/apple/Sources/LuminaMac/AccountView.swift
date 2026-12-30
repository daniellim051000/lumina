import LuminaCore
import SwiftUI
import UniformTypeIdentifiers
import UserNotifications

struct AccountView: View {
    @Environment(Store.self) var s
    @State var section = "Profile"
    @State var name = ""
    @State var zone = ""
    @State var theme = "system"
    @State var week = 1
    @State var notifications = false
    @State var version = 0
    @State var current = ""
    @State var password = ""
    @State var email = ""
    @State var emailPassword = ""
    @State var feedback = ""
    @State var category = "feedback"
    @State var confirm = false
    @State var devices: [Device] = []
    var body: some View {
        EditorFrame(title: s.user?.onboarded == false ? "Set up your workspace" : "Preferences") {
            Picker("Preferences", selection: $section) {
                ForEach(["Profile", "Security", "Help & data"], id: \.self) { Text($0) }
            }.pickerStyle(.segmented).labelsHidden()
            if section == "Profile" {
                TextField("Name", text: $name)
                TextField("Time zone", text: $zone)
                Picker("Appearance", selection: $theme) { ThemeOptions() }.pickerStyle(.segmented).onChange(
                    of: theme
                ) { s.saveTheme(theme) }
                Picker("Week starts on", selection: $week) {
                    Text("Sunday").tag(0)
                    Text("Monday").tag(1)
                }
                Toggle("Focus and reminder notifications", isOn: $notifications)
                Button("Choose profile image…") {
                    let panel = NSOpenPanel()
                    panel.allowedContentTypes = [.jpeg, .png]
                    if panel.runModal() == .OK, let file = panel.url {
                        s.perform {
                            let data = try Data(contentsOf: file)
                            s.avatarPath = nil
                            s.adopt(
                                try await s.api.uploadAvatar(
                                    data,
                                    mime: file.pathExtension.lowercased() == "png" ? "image/png" : "image/jpeg"))
                            reload()
                        }
                    }
                }
                HStack {
                    Button("Reload latest") {
                        Task {
                            await s.refresh()
                            reload()
                        }
                    }
                    Spacer()
                    Button(s.user?.onboarded == false ? "Start planning" : "Save preferences") { save() }.disabled(
                        s.busy || TimeZone(identifier: zone) == nil || name.isEmpty)
                }
                Button("Sign out") {
                    s.perform {
                        _ = try await s.api.logout()
                        s.clear()
                    }
                }
            } else if section == "Security" {
                Section("Email address") {
                    Text(s.user?.email ?? "")
                    TextField("New address", text: $email).textContentType(.emailAddress)
                    SecureField("Current password", text: $emailPassword).textContentType(.password)
                    Button("Enter verification code…") {
                        s.code = ""
                        s.panel = .verify
                    }
                    Button("Send verification code") {
                        s.perform {
                            _ = try await s.api.changeEmail(.init(email: email, password: emailPassword))
                            emailPassword = ""
                            s.notice = "Verification requested."
                        }
                    }.disabled(
                        email.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || emailPassword.isEmpty
                            || s.busy)
                }
                Section("Change password") {
                    SecureField("Current password", text: $current)
                    SecureField("New password", text: $password)
                    Button("Update password") {
                        s.perform {
                            _ = try await s.api.updatePassword(
                                .init(current_password: current, new_password: password))
                            current = ""
                            password = ""
                            s.notice = "Password updated."
                        }
                    }.disabled(current.isEmpty || password.isEmpty)
                }
                Section("Signed-in devices") {
                    ForEach(devices) { d in
                        HStack {
                            VStack(alignment: .leading) {
                                Text(d.name)
                                Text(
                                    d.current
                                        ? "This Mac" : "Last seen " + (instant(d.last_seen_at)?.formatted() ?? "")
                                ).font(.caption)
                            }
                            Spacer()
                            Button("Revoke") {
                                s.perform {
                                    _ = try await s.api.revokeDevice(id: d.id)
                                    if d.current { s.clear() } else { devices = try await s.api.devices().items }
                                }
                            }
                        }
                    }
                }
            } else {
                Section("Help & feedback") {
                    Text(
                        "Use ⌘N for personal capture, ⌥⌘N for a new task in the selected project and ⌘1–4 to switch views."
                    )
                    Picker("Category", selection: $category) {
                        ForEach(["feedback", "bug", "idea"], id: \.self) { Text($0.capitalized).tag($0) }
                    }
                    TextField("Your feedback", text: $feedback, axis: .vertical)
                    Button("Submit feedback") {
                        s.perform {
                            _ = try await s.api.feedback(.init(body: feedback, category: category))
                            feedback = ""
                            s.notice = "Feedback received."
                        }
                    }.disabled(feedback.isEmpty)
                }
                Section("Account data") {
                    Button("Export my data…") {
                        let p = NSSavePanel()
                        p.nameFieldStringValue = "lumina-export.json"
                        if p.runModal() == .OK, let file = p.url {
                            s.perform {
                                try await s.api.exportData().write(to: file, options: .atomic)
                                s.notice = "Export saved."
                            }
                        }
                    }
                    SecureField("Confirm password for deletion", text: $current)
                    Button("Delete account…", role: .destructive) { confirm = true }.disabled(current.isEmpty)
                }
            }
        }.task {
            s.previewingTheme = true
            reload()
        }.task(id: section) {
            if section == "Security" { do { devices = try await s.api.devices().items } catch { s.handle(error) } }
        }
        .onDisappear {
            s.previewingTheme = false
            if let user = s.user { s.saveTheme(user.theme) }
        }
        .confirmationDialog("Permanently delete your account?", isPresented: $confirm) {
            Button("Delete my account", role: .destructive) {
                s.perform {
                    _ = try await s.api.closeAccount(.init(password: current))
                    s.clear()
                }
            }
        }
    }
    func reload() {
        guard let u = s.user else { return }
        name = u.name
        zone = u.timezone
        theme = u.theme
        week = u.week_start
        notifications = u.notifications
        version = u.version
    }
    func save() {
        s.perform {
            if notifications && Bundle.main.bundleURL.pathExtension == "app" {
                notifications = try await UNUserNotificationCenter.current().requestAuthorization(options: [
                    .alert, .sound,
                ])
                if !notifications { s.notice = "System alerts are off. Reminders will appear in Lumina." }
            }
            if notifications && Bundle.main.bundleURL.pathExtension != "app" {
                s.notice = "Reminders appear in Lumina. Open the bundled Mac app for system alerts."
            }
            let profile = try await s.api.updateProfile(
                .init(
                    name: name, notifications: notifications, onboarded: true, theme: theme, timezone: zone,
                    version: version, week_start: week))
            s.previewingTheme = false
            s.adopt(profile)
            s.panel = nil
        }
    }
}
struct VerifyAddress: View {
    @Environment(Store.self) var s
    var body: some View {
        @Bindable var s = s
        EditorFrame(title: "Verify email") {
            TextField("Verification code or link", text: $s.code)
            Button("Verify email") {
                s.perform {
                    _ = try await s.api.verify(.init(token: extractedCode(s.code)))
                    s.code = ""
                    s.panel = nil
                    s.notice = "Email verified."
                }
            }.disabled(s.code.isEmpty || s.busy)
        }
    }
}
struct InvitesView: View {
    @Environment(Store.self) var s
    @State var invites: [Invitation] = []
    var body: some View {
        @Bindable var s = s
        EditorFrame(title: "Invitations") {
            Section("Join a project") {
                TextField("Invitation link or code", text: $s.code)
                Button("Accept invitation") {
                    s.perform {
                        let epoch = s.epoch
                        let p = try await s.api.acceptInvite(.init(token: extractedCode(s.code)))
                        guard epoch == s.epoch else { return }
                        s.code = ""
                        s.showProject(p)
                        s.panel = nil
                    }
                }.disabled(s.code.isEmpty)
            }
            Section("Pending invitations") {
                if invites.isEmpty { Text("No pending invitations.") }
                ForEach(invites) { i in
                    HStack {
                        VStack(alignment: .leading) {
                            Text(i.email)
                            Text(i.project_name).font(.caption)
                        }
                        Spacer()
                        Button("Revoke") {
                            s.perform {
                                _ = try await s.api.revokeInvite(id: i.id)
                                invites = try await s.api.listInvites().items
                            }
                        }
                    }
                }
            }
        }.task { do { invites = try await s.api.listInvites().items } catch { s.handle(error) } }
    }
}
struct ProjectEditor: View {
    let project: Project?
    @Environment(Store.self) var s
    @State var name = ""
    @State var color = "#006D63"
    @State var email = ""
    @State var confirm = false
    @State var version: Int?
    @State var changeOwner: Person?
    @State var member: Person?
    var current: Project? { s.projects.first { $0.id == project?.id } ?? project }
    var owner: Bool { current == nil || current?.owner_id == s.user?.id }
    var body: some View {
        EditorFrame(title: project == nil ? "New project" : "Project settings") {
            TextField("Name", text: $name).disabled(!owner)
            Picker("Color", selection: $color) {
                ForEach(
                    Array(
                        Set([
                            "#006D63", "#32658B", "#6654A2", "#B64535", "#925416", project?.color ?? "#006D63",
                        ])
                    ).sorted(), id: \.self
                ) { c in Label(c, systemImage: "circle.fill").foregroundStyle(Color(hex: c)).tag(c) }
            }.disabled(!owner)
            if owner {
                Button("Save project") {
                    s.perform {
                        let epoch = s.epoch
                        let input = ProjectInput(color: color, name: name, version: version)
                        let result: Project
                        if let p = project {
                            result = try await s.api.editProject(id: p.id, input)
                        } else {
                            result = try await s.api.addProject(input)
                        }
                        guard s.epoch == epoch else { return }
                        s.showProject(result)
                        s.panel = nil
                    }
                }.disabled(name.isEmpty || s.busy)
            }
            if let p = current {
                Button("Reload latest") {
                    Task {
                        await s.refresh()
                        if let latest = s.projects.first(where: { $0.id == p.id }) {
                            name = latest.name
                            color = latest.color
                            version = latest.version
                        }
                    }
                }
                Section("Members") {
                    ForEach(p.members) { person in
                        HStack {
                            Text(person.name)
                            Spacer()
                            if p.owner_id == person.id {
                                Text("Owner").font(.caption)
                            } else if owner {
                                Menu("Manage") {
                                    Button("Transfer ownership") { changeOwner = person }
                                    Button("Remove member", role: .destructive) { member = person }
                                }
                            }
                        }
                    }
                }
                if owner {
                    Section("Invite a member") {
                        Text("\(s.invitesLeft) new-account invitations available").font(.caption)
                        TextField("Email address", text: $email)
                        Button("Send invitation") {
                            s.perform {
                                _ = try await s.api.invite(id: p.id, .init(email: email))
                                email = ""
                                s.notice = "Invitation created."
                            }
                        }.disabled(email.isEmpty || s.busy)
                    }
                    Button("Delete project…", role: .destructive) { confirm = true }
                }
            }
        }.task {
            version = project?.version
            name = project?.name ?? ""
            color = project?.color ?? "#006D63"
        }
        .confirmationDialog("Delete this project and its tasks?", isPresented: $confirm) {
            Button("Delete project", role: .destructive) {
                s.perform {
                    if let p = project {
                        let epoch = s.epoch
                        _ = try await s.api.deleteProject(id: p.id, version: version ?? p.version)
                        guard s.epoch == epoch else { return }
                        s.projects.removeAll { $0.id == p.id }
                        s.tasks.removeAll { $0.project_id == p.id }
                        s.reconcileScope()
                        s.navigate("Tasks")
                        s.panel = nil
                    }
                }
            }
        }
        .alert(
            "Transfer project ownership?",
            isPresented: .init(get: { changeOwner != nil }, set: { if !$0 { changeOwner = nil } }),
            presenting: changeOwner
        ) { person in
            Button("Transfer") {
                s.perform {
                    if let p = project {
                        _ = try await s.api.transfer(id: p.id, .init(user_id: person.id))
                        s.panel = nil
                    }
                }
            }
            Button("Cancel", role: .cancel) {}
        }
        .alert(
            "Remove project member?",
            isPresented: .init(get: { member != nil }, set: { if !$0 { member = nil } }),
            presenting: member
        ) { person in
            Button("Remove", role: .destructive) {
                s.perform {
                    if let p = project {
                        _ = try await s.api.removeMember(id: p.id, member: person.id)
                        s.panel = nil
                    }
                }
            }
            Button("Cancel", role: .cancel) {}
        }
    }
}
