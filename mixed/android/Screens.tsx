// Opt-in Android multi-screen TSX entry reusing the shared mobile screens root
// on primary surface 0 (no desktop Window, no peer slots, no guide/channel host).
import { mountMobileScreens } from "../MobileScreens";

await mountMobileScreens();
