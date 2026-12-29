import LuminaCore
import SwiftUI

struct LoginView: View {
    @Environment(Store.self) var s
    @Environment(\.colorScheme) var mode
    @FocusState var fieldFocus: String?
    @State var email = ""
    @State var password = ""
    @State var name = ""
    var body: some View {
        @Bindable var s = s
        GeometryReader { geo in
            HStack(spacing: 0) {
                if geo.size.width >= 850 {
                    ZStack(alignment: .bottomLeading) {
                        Coast()
                        VStack(alignment: .leading, spacing: 9) {
                            Text(mode == .dark ? "Moonrise" : "First light").font(
                                .system(size: 48, design: .serif)
                            ).italic()
                        }.foregroundStyle(.white).shadow(color: .black.opacity(0.4), radius: 6).padding(38)
                    }.frame(width: geo.size.width * 0.48)
                }
                ScrollView {
                    VStack(alignment: .leading, spacing: 20) {
                        Brand(size: 32).padding(.bottom, 22)
                        Kicker("Private beta")
                        Text(s.auth == "Sign in" ? "Welcome back." : s.auth).font(
                            .system(size: 43, design: .serif)
                        ).tracking(-1.6)
                        if ["Register", "Sign in", "Forgot password"].contains(s.auth) {
                            field("Email address") {
                                TextField("Your email", text: $email).textContentType(.username)
                            }
                        }
                        if s.auth == "Register" { field("Your name") { TextField("Name", text: $name) } }
                        if ["Register", "Reset password", "Verify email"].contains(s.auth) {
                            field(s.auth == "Register" ? "Invitation code" : "Verification or reset code") {
                                TextField("Paste code or link", text: $s.code)
                            }
                        }
                        if ["Sign in", "Register", "Reset password"].contains(s.auth) {
                            field("Password") { SecureField("Password", text: $password) }
                        }
                        Button {
                            submit()
                        } label: {
                            HStack {
                                Text(s.auth == "Forgot password" ? "Request reset link" : s.auth)
                                Spacer()
                                Image(systemName: "arrow.right")
                            }
                        }.buttonStyle(Primary()).keyboardShortcut(.defaultAction).disabled(s.busy)
                        if s.auth == "Sign in" {
                            HStack {
                                Button("Use an invitation") { s.auth = "Register" }
                                Spacer()
                                Button("Forgot password?") { s.auth = "Forgot password" }
                            }
                            Menu("Have a code?") {
                                Button("Verify email") { s.auth = "Verify email" }
                                Button("Reset password") { s.auth = "Reset password" }
                            }.fixedSize()
                        } else {
                            Button("Back to sign in") { s.auth = "Sign in" }
                        }
                        Divider()
                        Picker("Appearance", selection: Binding(get: { s.theme }, set: s.saveTheme)) {
                            ThemeOptions()
                        }.pickerStyle(.segmented)
                    }.buttonStyle(.link).frame(maxWidth: 360).padding(36).frame(
                        maxWidth: .infinity, minHeight: geo.size.height)
                }
            }
        }
    }
    func field<V: View>(_ label: String, @ViewBuilder input: () -> V) -> some View {
        VStack(alignment: .leading, spacing: 7) {
            Text(label).font(.callout.weight(.medium))
            input().focused($fieldFocus, equals: label).accessibilityLabel(label).textFieldStyle(.plain).padding(
                11
            ).background(
                Color.tone("surface"), in: RoundedRectangle(cornerRadius: 7)
            ).overlay(
                RoundedRectangle(cornerRadius: 7).stroke(
                    Color.tone(fieldFocus == label ? "accent" : "line"), lineWidth: fieldFocus == label ? 1.5 : 1
                ).allowsHitTesting(false))
        }
    }
    func submit() {
        let token = extractedCode(s.code)
        s.perform {
            switch s.auth {
            case "Sign in": try await s.login(.init(email: email.lowercased(), password: password))
            case "Register":
                _ = try await s.api.register(
                    .init(
                        email: email, invitation: token, name: name, password: password,
                        timezone: TimeZone.current.identifier))
                s.pendingInvitation = token
                s.code = ""
                s.auth = "Verify email"
                s.notice = "Check your email for your verification code."
            case "Verify email":
                _ = try await s.api.verify(.init(token: token))
                s.auth = "Sign in"
                s.code = ""
                s.notice = "Email verified."
            case "Forgot password":
                _ = try await s.api.forgot(.init(email: email))
                s.auth = "Reset password"
                s.notice = "Check your email for a reset code."
            default:
                _ = try await s.api.reset(.init(password: password, token: token))
                s.auth = "Sign in"
                s.code = ""
                s.notice = "Password updated."
            }
            password = ""
        }
    }
}
func extractedCode(_ input: String) -> String {
    let value = input.trimmingCharacters(in: .whitespacesAndNewlines)
    if let fragment = value.split(separator: "#").last, let eq = fragment.firstIndex(of: "="),
        ["verify", "reset", "invite"].contains(String(fragment[..<eq]))
    {
        return String(fragment[fragment.index(after: eq)...]).removingPercentEncoding ?? value
    }
    return value
}
struct ThemeOptions: View {
    var body: some View {
        Text("System").tag("system")
        Text("Light").tag("light")
        Text("Dark").tag("dark")
    }
}
