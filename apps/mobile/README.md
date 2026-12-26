# Hoplet Mobile

The Tauri 2 client pairs with multiple Hoplet servers. Open **Account → Paired devices → Pair device** in the dashboard, choose a role and expiry, then scan the QR in **Pair server**. Check the displayed address and give the phone a recognizable name. For a headless server, enter the HTTPS address and the single-use code from the CLI. A legacy server QR fills only the code.

## Connectivity and recovery

- For public servers, use the HTTPS dashboard origin. For Tailscale, connect the phone to the tailnet and use the server's HTTPS MagicDNS name. For LAN, use the reachable HTTPS name or IP, including a nonstandard port. A loopback dashboard on another machine is unreachable from the phone.
- Compare an untrusted certificate's SHA-256 fingerprint against a trusted copy from the server before pairing. A changed pin stops requests. Verify the rotation independently and pair again with a fresh code.
- Enroll biometrics on the phone before pairing. The native process unlocks the saved list for its lifetime. Android uses Keystore, iOS uses Keychain. Android disables backups and screen capture. The webview never receives device tokens.
- **Forget** removes a local pairing. To revoke a lost phone, use **Account → Paired devices → Revoke** on each server. Revoke obsolete entries after re-pairing. An offline phone cannot learn about revocation until it reconnects.
- The offline view stores resource names, IDs, project names, states, versions and usage metrics in webview storage. It includes no credentials. Refresh runs while viewing a server and backs off after failures. Mutations require live data and are never queued. Check the actual state before retrying a timed-out action.

## Development

From the repo root, install Node 24, pnpm 12, stable Rust and run `pnpm install --frozen-lockfile`. Run `pnpm build:mobile` and `pnpm --filter hoplet-mobile test`. The frontend alone has no native IPC.

### Android

Use JDK 17, Android SDK 36 and NDK 28. Set `ANDROID_HOME` and `NDK_HOME`. The Android Studio project is checked in. Avoid regenerating it over the manifest, activity and Gradle changes.

```sh
rustup target add aarch64-linux-android
pnpm mobile:android dev
pnpm mobile:android build --debug --target aarch64 --apk
```

The minimum is Android 12 with an up-to-date System WebView. For an x86_64 emulator, add the matching Rust target. APKs are under `src-tauri/gen/android/app/build/outputs/apk`.

### iOS

Use macOS with Xcode, XcodeGen and CocoaPods. The deployment target is iOS 16.4. Generate the Xcode project on the Mac. The source of truth for privacy descriptions is `src-tauri/Info.plist`.

```sh
pnpm mobile:ios init --ci
pnpm mobile:ios build --debug --target aarch64-sim --ci
pnpm mobile:ios dev
```

Set the Apple development team and provisioning profile in Xcode for physical devices. Release distribution requires platform signing.

## Maintenance

Keep commands in `src-tauri/src/mobile.rs` and their typed callers in `src/lib/ipc.ts`. Reuse hoplet-client for every network call. Never expose keystore commands to the webview. Update the snapshot allowlist and offline sanitizer separately. The QR contract test imports the dashboard encoder directly.

Before release, exercise both platforms with camera denial, biometric cancellation, expired and replayed codes, foreground resume, offline startup, certificate rotation, a read-only role, server-side revocation and a second paired server. Confirm revocation clears the affected cache and leaves the other server usable.
