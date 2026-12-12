# Android measurements

Run these commands from `experiments/clash-rs` on macOS or x86-64 Linux with
Python 3.10+, CMake, Ninja and the repository's Rust toolchain. Point
`ANDROID_HOME` at the SDK with platform 36, build tools 36.0.0, platform tools
and NDK 30.0.16248370. The script sets the API 26 cross-compilers per target.
Both commands hold an exclusive lock while using the shared build outputs.
The host tests need only Python.

```sh
python3 -m unittest test_android
rustup target add --toolchain 1.99.1 aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
python3 android.py size
```

To measure one ABI, append its name, e.g. `python3 android.py size arm64-v8a`.
The script checks the exported `patina_clash_probe` in two stripped release
libraries. The baseline has no features. The other build links the engine
startup and shutdown code. Both omit the traffic generator, test peer and
Patina application. The script packages each in an unsigned APK with the
same manifest, stores each native library uncompressed, checks 16 KiB ZIP
alignment, and reports APK bytes and deltas. Combined totals include padding
between libraries. This estimates the cost of a standalone library. Linking
into Patina could change dependency sharing, stripping and packaging costs.
The temporary APKs are for measurement only. They are never signed or installed.

## Synthetic transfer

Select a test TV running Android 8.0 or newer with USB debugging enabled
and `timeout` available in its shell. Replace the example serial with the
explicit serial from `adb devices`.

```sh
python3 android.py run --serial emulator-5554
```

The script builds a separate release executable for the device's primary
ABI and runs it under the adb shell in a unique directory in
`/data/local/tmp`. It sets a 180-second device deadline, a 200-second
host deadline for the run, and removes that directory on exit. The probe
runs in its own terminal so Ctrl-C can interrupt it. If the host or adb
connection drops, the device may run until its deadline and cleanup may
fail. Wait for the deadline before restarting a disconnected measurement.
The synthetic peer and client share the device's CPU.
Keep the raw samples and record the hardware or AVD profile, OS and ABI.
An emulator checks functionality but cannot establish physical TV performance.

On Apple silicon, a disposable TV emulator can be created in a separate
shell using the SDK command-line tools. Use an available even console
port and a new AVD directory. Wait for boot completion before running
the probe. Close the emulator when finished and remove that temporary AVD.

```sh
export ANDROID_AVD_HOME="$(mktemp -d)"
image='system-images;android-36;android-tv;arm64-v8a'
sdkmanager "$image" emulator
echo no | avdmanager create avd -n clash-tv -k "$image"
"$ANDROID_HOME/emulator/emulator" -avd clash-tv -port 5554 -no-snapshot
avdmanager delete avd -n clash-tv
```
