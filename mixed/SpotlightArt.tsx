import { Image, View, registerFont } from "nsh";
import type { SportsSpotlight } from "./native";
import { stadium, barlowBold } from "./SpotlightAssets";
export { stadium };
export const headline =
  "Barlow Condensed, Roboto Condensed, Roboto, sans-serif";
let requested = false;
export function ensureSportsFont() {
  if (requested) return;
  requested = true;
  loadHeadline(barlowBold);
}
// NSH hosts may lack atob. A host without font support uses the fallback family.
function loadHeadline(encoded: string) {
  const alphabet =
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  const bytes = new Uint8Array(
    Math.floor((encoded.replace(/=+$/, "").length * 3) / 4),
  );
  let bits = 0,
    acc = 0,
    j = 0;
  for (let i = 0; i < encoded.length; i++) {
    const n = alphabet.indexOf(encoded[i]);
    if (n < 0) break;
    acc = (acc << 6) | n;
    bits += 6;
    if (bits >= 8) {
      bits -= 8;
      bytes[j++] = (acc >> bits) & 255;
    }
  }
  registerFont(bytes).catch(() => {});
}

export function SpotlightArt(t: SportsSpotlight) {
  const tall = t.width < t.height;
  const ink = t.window.slice(0, 7);
  const fade = ink + "00";
  return (
    <View
      accessible={false}
      style={{
        position: "absolute",
        top: 0,
        left: 0,
        right: 0,
        bottom: 0,
        pointerEvents: "none",
      }}
    >
      <View
        style={{
          position: "absolute",
          top: 0,
          left: tall ? 0 : "26%",
          right: 0,
          height: tall ? (t.width * 9) / 16 : "79%",
          backgroundColor: t.alt,
        }}
      >
        {stadium ? (
          <Image
            src={stadium}
            style={{ width: "100%", height: "100%", objectFit: "cover" }}
          />
        ) : null}
      </View>

      <View
        style={{
          position: "absolute",
          top: 0,
          left: 0,
          right: 0,
          bottom: 0,
          height: tall ? (t.width * 9) / 16 : t.height,
          backgroundImage: tall
            ? `linear-gradient(to bottom, ${ink} 0%, ${ink}AD 15%, ${fade} 34%, ${fade} 52%, ${ink}CC 78%, ${ink} 100%)`
            : `linear-gradient(to right, ${ink} 0%, ${ink} 26%, ${ink}E8 34%, ${ink}8A 46%, ${fade} 70%)`,
        }}
      />
      {tall ? (
        <View
          style={{
            position: "absolute",
            top: Math.floor((t.width * 9) / 16) - 1,
            left: 0,
            right: 0,
            bottom: 0,
            backgroundColor: ink,
          }}
        />
      ) : null}
      {!tall ? (
        <View
          style={{
            position: "absolute",
            top: 0,
            left: 0,
            right: 0,
            bottom: 0,
            backgroundImage: `linear-gradient(to bottom, ${ink}EE 0%, ${fade} 25%, ${fade} 43%, ${ink} 71%)`,
          }}
        />
      ) : null}
    </View>
  );
}
