import { Image, View } from "nsh";
import type { SportsSpotlight } from "./native";

// The development launcher supplies an offline stadium photograph and a licensed font.
export const stadium: string = "";
export const headline = "Roboto Condensed, Roboto, sans-serif";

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
