# Signed UI updates

Patina can use NSH to update the whole Screens UI on the next launch. The feature is opt-in at build time. In a configured host, open **Settings → Check for UI updates**. Review the offered version, choose **Download UI update**, quit and reopen. On mobile, start the app from a cold launch. The panel reports which UI is actually running. Opening Settings makes no network request.

On a TV remote or keyboard, press Down past the last page or the last row to reach the button, then OK. Up returns to where you were. Back returns to the pages.

| Delivery | Use |
|---|---|
| Native packages | Rust, player, permissions, NSH, any bridge or public SDK change (including every Default view), trusted keys or server changes |
| Signed NSH package | Reviewed first-party screens in `mixed/` outside the public SDK, and optionally bundled guides |
| Plugin gallery | Independent guide selection, installation and removal where the host provides the gallery |

Desktop uses the same host adapter on Linux, Windows and macOS. Android support is restricted to a disposable validation debug variant. iOS keeps its embedded launcher. Ordinary release builds have no configured OTA feed. Keep store distribution separate pending review.

## Build a disposable desktop host

Use an isolated profile, the pinned NSH CLI and TypeScript compiler, and the repository's normal native build prerequisites. On Linux set the approved mpv library path before launching. All files below live outside the checkout. The example URL is intentionally unreachable. Replace it with your controlled HTTPS test endpoint to exercise the network.

```sh
set -eu
umask 077
lab=$(mktemp -d)
id=$(python3 tools/ci/ui_contract.py desktop)
for key in root release manifest; do "$NSH_CLI" keygen "$lab/$key"; done
"$NSH_CLI" certify --root "$lab/root.secret" --key "$lab/release.pub" \
  --apps "$id" -o "$lab/release.cert"
python3 tools/ci/ui_updater.py desktop --output "$lab/host.json" \
  --root "$lab/root.pub" --manifest-key "$lab/manifest.pub" \
  --version 1.0.0 --build 1 --url "https://example.invalid/$id/latest.json"
"$NSH_CLI" build mixed/Lab.tsx -o "$lab/embedded"
PATINA_COMPILED_UI="$lab/embedded/bundle.js" PATINA_UI_OTA_CONFIG="$lab/host.json" \
  cargo build --locked -p iptv-app --bin iptv-app --features ui-ota
```

The config validator checks the platform ID at build time. The ID incorporates the bridge declarations, SDK pin and NSH revision. Installed hosts refuse a package with another ID.

The pin covers every byte of `patina-sdk`, including the `Default*.tsx` views. **A signed update therefore cannot change a Default view**, even by a comment. Ship that change in a native build. This is deliberate. The pin cannot tell an interface change from an edit inside a view, and leaving it out would let installed hosts accept packages they refuse today.

Keep bridge declarations current. This fingerprint cannot detect a semantic change to a native callback with an unchanged signature. Use a new native build for such changes. The OS identity and Rust profile are preserved. NSH storage and package history are scoped to the contract ID.

For Android, generate a separate config and certificate for `android`. Build fresh native artifacts from the current Android Screens entry first. Set `IPTV_VALIDATION_APP_ID=com.hantekllc.iptvrs.validation` and `IPTV_ANDROID_UI_UPDATER` to the absolute config path for the debug Gradle build. Do not combine with the separate guide overlay, pilot, or previous-TSX renderer.

## Prepare a release

Keep the root secret offline. Use separate release and manifest signers. Use only public keys in host configs. Never commit signing material. The command below stages files locally. It does not upload or activate a channel.

```sh
python3 tools/ci/ui_release.py --platform desktop --config "$lab/host.json" \
  --build 2 --version 1.0.1 --base-url "https://example.invalid/$id/build-2" \
  --key "$lab/release.secret" --cert "$lab/release.cert" \
  --manifest-key "$lab/manifest.secret" --directory "$lab/dist"
"$NSH_CLI" verify "$lab/dist/"*.nshpkg --root "$lab/root.pub"
```

To include Cinema and UHF, add `--guides /absolute/path/to/archives`. The builder checks the existing gallery authorization for `cinema.zip` and `uhf.zip`, including archive and code digests. Keep supplying both on subsequent releases if the channel offers guides. Each update replaces the whole UI. Bundled code shares the host's JS realm. Never sign unreviewed user plugins into this feed.

Reserve a unique, increasing build per channel. The tool checks the embedded build and cannot know the highest build previously published to your server. Test the exact signed bytes before distribution. Serve the immutable package at its manifest URL and publish `latest.json` and `latest.json.sig` as a matching pair. The host trusts the configured manifest key and certified app-specific package root. Use separate test keys and channels from production.

## Qualification and recovery

Run `python3 tools/ci/test-publish-ui.py` with NSH_CLI and NSH_TSC set. Use `tools/ci/compare_ui.py --help` for the paired Linux Settings checks. Check the signed package on the real target as well. Confirm the offered version, explicit download, next launch, preserved settings and recovery from a broken package. Run guide selection and restart checks for bundled guides.

A trial is installed when the UI mounted Patina's main screen and then either ran for the health interval or was closed by the viewer. A UI that throws at startup, shows nothing or lacks required screens is deleted, and so is one whose process dies. An ordinary event-handler bug, or a screen that mounts and draws nothing, may survive this check. Reissue a corrected UI under a higher build.

On desktop the host (`crates/iptv-app/src/host/native/ui_updates.rs`) also recovers from interruptions. Every row ends on a verified UI of the same contract:

| Interruption | Next launch |
|---|---|
| Download cut off | Runs the installed UI. The next download resumes |
| Trial crashed, failed or showed nothing | Runs the installed UI, or the embedded one without any |
| Process ended, or a file operation failed, while a healthy UI was being installed | Finishes the installation. Until that succeeds, runs a UI that the trust state accepts |
| Trust state damaged or missing | Restores it from the synced copy in `trust-backup/`, which never has a lower accepted build |
| Trust state and copy both damaged | Runs the embedded UI without the update panel. Nothing is reset, because that would allow older builds again |
| Package for another contract, a newer runtime, an untrusted key, or altered | Deletes it and runs the installed UI |

To recover from the row with both states damaged, install a native build with a new contract ID or remove the disposable profile. Android uses NSH's own launcher, so it has none of these host additions. There, a failure after the trust state advances falls back to the embedded UI, a damaged trust state stops UI updates and a blank UI can be installed.

Keep [the independent packaged rollback](rollout.md) available. A rollback build should omit the OTA configuration to avoid selecting the broken channel again.
