// The bridge's seal check, run inside a synthetic app bundle: exit 0 when the
// running app's signature is valid, 3 when it is not (test-macos-dmg.py).
#import "../../../crates/iptv-app/src/host/updates/macos_sparkle.m"

int main(void) {
    @autoreleasepool {
        return PatinaSignedProcess() ? 0 : 3;
    }
}
