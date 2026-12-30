# Lumina 2.0 private beta readiness

The local build supports end-to-end testing. Distribution and hosted operation still require the checks below.

## Local evidence

- The Rust test suite and the Mailpit journey passed with a native PostgreSQL 15 instance. A new account received an invitation and verification code, used web and device sessions, received a private reminder, started and paused a shared timer, and deleted the account. The test confirmed that the old browser session lost access.
- The release web bundle passed Chrome interaction tests and loaded through Caddy against the integrated API. Both light and dark modes were inspected. A live task created on the web appeared in SwiftUI and the Mac completion returned to the browser without a manual reload.
- The Mac tests passed using an isolated local API, including the authenticated event stream. The Debug app and unsigned Release app built successfully. The Release test used a placeholder HTTPS endpoint solely to inspect configuration.
- The native packaging check exercised separate API and worker processes, the release site, sign-in, an authorized read, logout, and password recovery delivery through Mailpit. A local logical database restore verified core row counts and constraints in a fresh database.
- The dependency scan reported no known vulnerabilities in the lockfile. It flagged four unmaintained crates. Track replacements for chrono and chrono-tz, and review upstream dependencies on paste and unsafe-libyaml. Re-run the scan for each release candidate.

## Release checks

1. Run the GitHub Actions workflow against the candidate commit on Linux and macOS. Verify container startup, the packaged API and worker smoke test, RustFS upload and deletion, and both image scans. The development Docker daemon was unavailable for the native checks above.
2. Configure independent staging and production services using the [deployment guide](v2.md). In staging, verify TLS, private bucket policies, signed webhook events, the Resend allowlist and suppression behavior. Confirm a retry produces one invitation, and that tokens and personal content stay out of logs and telemetry.
3. Test membership removal, ownership transfer, password-confirmed email changes, device revocation and account erasure using disposable staging accounts. Exercise recovery after losing database connectivity, mail delivery and storage access. Confirm failed avatar deletion remains queued until cleanup succeeds.
4. Restore managed PostgreSQL and the object store to an isolated environment. Record the recovery timestamp, measured data loss and elapsed restoration time. Verify the 15-minute recovery point and four-hour recovery time targets. Demonstrate rollback to the previous API and web images without breaking the candidate Mac client.
5. Configure the actual HTTPS endpoint, registered bundle, Apple team and App Store Connect record. Sign the [Mac archive](../apps/apple/README.md), validate it, and verify Keychain persistence and system notifications on a test Mac. Only distribute the approved build to the invited beta group after these checks.

## Repeat the native packaging check

Use a dedicated loopback `TEST_DATABASE_URL` ending in `_test`, a running Mailpit, and Caddy on PATH. Ports 5160 and 5320 must be available. The test starts and stops its own processes. It seeds the test database and uses only the local mailbox.

```sh
just build-api
just web-bundle
bash infrastructure/package-smoke.sh native
```

For browser regression testing, point `LUMINA_WEB_DIST` to the absolute path of `.local/web-image/site` and run `apps/web/tests/browser.py` with Playwright and Chrome installed. The browser suite uses fixtures. For the Mac integration test, set `LUMINA_TEST_PORT` to the loopback API port and supply the local fixture password via `LUMINA_DEMO_PASSWORD` before running `swift test` in `apps/apple`.
