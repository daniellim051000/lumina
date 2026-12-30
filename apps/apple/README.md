# Lumina for Mac

Run on macOS 14 or later with Xcode and Swift 5.10 or later. Start the seeded service using the repository's [development instructions](../../docs/v2.md). The local API is `http://localhost:5150/api/v1`.

Run `just mac` from the repository root, or use these commands in `apps/apple`.

```sh
swift run LuminaMac
swift test
xcodebuild -project Lumina.xcodeproj -scheme Lumina -configuration Release \
    -derivedDataPath .build/Xcode CODE_SIGNING_ALLOWED=NO \
    LUMINA_API_URL=https://staging.example.test/api/v1 build
```

Open `Lumina.xcodeproj` for a native application bundle with the app icon, sandbox, notification permission and `lumina://` URL handling. The SwiftPM executable displays in-app alerts. Both builds store device bearer credentials in Keychain, scoped to the API URL.

If a rebuilt local Debug app cannot restore a Keychain session within three seconds, it offers a temporary sign-in and keeps that session in memory. Signed Release builds continue to require Keychain for sign-in. Late restoration results are ignored.

## Using the app

Use ⌘1 for Tasks, ⌘2 for Focus, ⌘3 for Journal and ⌘4 for Insights. ⌘, opens preferences. In Tasks, ⌘F focuses search and ⌥⌘N creates a task in the selected project. Global quick capture (⌘N) always starts personal and unscheduled. Use ⌘Return to save.

Tasks opens in List with all open work. Switch to Board or Calendar without losing your filters. Reset restores the opening view. Select a task to edit it, or use its actions menu to change its status or link it to focus. Open Daily tools for the timer, progress and mood check-in. The calendar uses your profile time zone and week start. Click a day to schedule a new task, or drag an existing task to change its scheduled date. A move past the deadline opens the editor for review.

Use the project selector to create a project, open Invitations, or choose a project and then Manage project. Paste invitation, verification and reset links or codes into the corresponding form. The bundled app also accepts `lumina://auth#invite=…`, `#verify=…` and `#reset=…`. After registration and verification, sign in and open Invitations to accept a project invitation explicitly.

The app listens for authenticated refresh events on `/events` and reloads open comment threads with the workspace. It coalesces bursts, refreshes after successful writes, and falls back to six-second polling while reconnecting. The server sends an initial refresh and a heartbeat every 30 seconds. The countdown uses server time and the end timestamp. In-app notices and system alerts use generic text. Task drafts use per-user preferences. Open Drafts in Tasks to recover unfinished captures, including drafts from older versions. Journal drafts use private, per-user files in Application Support. Reopen the same editor to resume. On a version conflict, copy any edits you want to keep before choosing Reload latest. Sign-out and revocation clear the local drafts. Starting offline requires a connection to restore the authenticated workspace.

## Contract and checks

`LuminaCore` contains the generated Codable models and URLSession service. Run `python3 Tools/generate.py` after contract changes. The script reads `../../contracts/openapi.json`. The two resource files in `Sources/LuminaMac/Resources` are copies of the shared design sources. The application icon uses the same SVG mark.

`swift test` runs the isolated tests. The optional development test opens and closes a temporary demo device session. Set `LUMINA_TASK_ROUNDTRIP=1` on a disposable local database to create, reschedule, complete and delete a test task. To include the demo test and render review images with zsh, start the seeded service and run the following commands. The first line reads the demo password silently.

```sh
read -rs LUMINA_DEMO_PASSWORD
export LUMINA_DEMO_PASSWORD
mkdir -p .build/Review
LUMINA_REVIEW="$PWD/.build/Review" swift test
unset LUMINA_DEMO_PASSWORD
```

The native render tests capture [List in light mode](Review/List-light.png), [Board in dark mode](Review/Board-dark.png) and [Calendar in light mode](Review/Calendar-light.png) using isolated sample data. To regenerate all sizes, themes and layouts without a running server, run the following from `apps/apple`.

```sh
mkdir -p .build/Review
env -u LUMINA_DEMO_PASSWORD LUMINA_REVIEW="$PWD/.build/Review" swift test
```

## Signed release

1. In the Lumina target, set the registered bundle identifier, Apple Developer team and signing configuration. Confirm the App Store Connect macOS record uses that identifier. Increment the build number for each archive.
2. Set the Release build setting `LUMINA_API_URL` to the hosted HTTPS API ending in `/api/v1`. Debug uses localhost for development. The Xcode Release build requires an explicit hosted URL. Replace the example address used for the unsigned build with your service address before archiving. A Release app with missing or invalid configuration shows an error at startup. The SwiftPM Release executable reads the same setting from its environment. Check the exported bundle with `plutil -extract LuminaAPI raw Lumina.app/Contents/Info.plist` before distribution. Keep the sandbox's outgoing network and user-selected read/write permissions for sync, avatar selection and export.
3. Select the shared Lumina scheme and My Mac, then Product → Archive. Validate the archive in Organizer and check the signed build on a test account, including notification permission, credential restoration, session revocation and file export.
4. When authorized for distribution, use Organizer → Distribute App → App Store Connect. After processing, assign the build to the intended TestFlight group.
