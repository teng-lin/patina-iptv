// Opt-in Android multi-screen TSX entry reusing the shared mobile screens root
// on primary surface 0 (no desktop Window, no peer slots, no guide/channel host).
import { nativeModule, View } from "nsh";
import { mountMobileScreens } from "../MobileScreens";
import { PassiveToastBubble } from "../ToastBubble";
import { updatesFor } from "../Updates";
import type { PassiveToastFrame } from "../native";

const { UpdatesPilot } = nativeModule<typeof import("../native")>("patina/desktop");
const updates = await UpdatesPilot.frame(0);
const ExitConfirmation = (frame: PassiveToastFrame) => PassiveToastBubble(frame.text, frame.style, "tsx-exit-confirmation");

await mountMobileScreens({
  renderExitConfirmation: ExitConfirmation,
  renderUpdates: () => (
    <View testID="tsx-update-panel" style={{ flex: 1, width: "100%" }}>{updatesFor(updates)}</View>
  ),
});
