// Opt-in Android multi-screen TSX entry reusing the shared mobile screens root
// on primary surface 0 (no desktop Window, no peer slots, no guide/channel host).
import { mountMobileScreens } from "../MobileScreens";
import { PassiveToastBubble } from "../ToastBubble";
import type { PassiveToastFrame } from "../native";

const ExitConfirmation = (frame: PassiveToastFrame) => PassiveToastBubble(frame.text, frame.style, "tsx-exit-confirmation");

await mountMobileScreens(ExitConfirmation);
