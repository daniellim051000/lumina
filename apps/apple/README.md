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

## Using the app

Use ⌘N for capture, ⌘1 through ⌘6 for navigation, ⌘F for task search, ⌘Return to save a task and ⌘, for preferences. Select a task title to edit its details or use the context menu to link it to focus. Today includes overdue work. Inbox shows personal tasks. Upcoming groups future tasks by their next date. An inline capture in Upcoming schedules the task for tomorrow.

Paste invitation, verification and reset links or codes into the corresponding form. The bundled app also accepts `lumina://auth#invite=…`, `#verify=…` and `#reset=…`. After registration and verification, sign in and use Preferences → Membership to accept a project invitation explicitly.

The app listens for authenticated refresh events on `/events` and reloads open comment threads with the workspace. It coalesces bursts, refreshes after successful writes, and falls back to six-second polling while reconnecting. The server sends an initial refresh and a heartbeat every 30 seconds. The countdown uses server time and the end timestamp. In-app notices and system alerts use generic text. Task and inline capture drafts use per-user preferences. Journal drafts use private, per-user files in Application Support. Reopen the same editor to resume. On a version conflict, copy any edits you want to keep before choosing Reload latest. Sign-out and revocation clear the local drafts. Starting offline requires a connection to restore the authenticated workspace.

## Contract and checks

`LuminaCore` contains the generated Codable models and URLSession service. Run `python3 Tools/generate.py` after contract changes. The script reads `../../contracts/openapi.json`. The two resource files in `Sources/LuminaMac/Resources` are copies of the shared design sources. The application icon uses the same SVG mark.

`swift test` runs the isolated tests. The optional development test opens and closes a temporary demo device session. To include that test and render review images with zsh, start the seeded service and run the following commands. The first line reads the demo password silently.

```sh
read -rs LUMINA_DEMO_PASSWORD
export LUMINA_DEMO_PASSWORD
mkdir -p .build/Review
LUMINA_REVIEW="$PWD/.build/Review" swift test
unset LUMINA_DEMO_PASSWORD
```

The [light Today](Review/Today-light.png) and [dark Today](Review/Today-dark.png) images show the seeded API in a 1280 × 840 SwiftUI hosting window. The [light login](Review/Login-light.png) and [dark login](Review/Login-dark.png) images use the signed-out view. The render tests also exercise narrow windows, long task names, the offline state, empty lists, the three activity screens and five editors.

## Signed release

1. In the Lumina target, set the registered bundle identifier, Apple Developer team and signing configuration. Confirm the App Store Connect macOS record uses that identifier. Increment the build number for each archive.
2. Set the Release build setting `LUMINA_API_URL` to the hosted HTTPS API ending in `/api/v1`. Debug uses localhost for development. The Xcode Release build requires an explicit hosted URL. Replace the example address used for the unsigned build with your service address before archiving. A Release app with missing or invalid configuration shows an error at startup. The SwiftPM Release executable reads the same setting from its environment. Check the exported bundle with `plutil -extract LuminaAPI raw Lumina.app/Contents/Info.plist` before distribution. Keep the sandbox's outgoing network and user-selected read/write permissions for sync, avatar selection and export.
3. Select the shared Lumina scheme and My Mac, then Product → Archive. Validate the archive in Organizer and check the signed build on a test account, including notification permission, credential restoration, session revocation and file export.
4. When authorized for distribution, use Organizer → Distribute App → App Store Connect. After processing, assign the build to the intended TestFlight group.
