// Non-sensitive Parental modal chrome rendered around the native PIN/keypad/recovery body.
// PIN digits, masked dots, attempts, recovery codes, and all validation stay native in Rust.
import { Text, View } from "nsh";
import type { JSX } from "nsh";
import type { ParentalChromeFrame } from "./native";
import { PATINA_THEME } from "./settingsTheme";

type CancelAction = (mount: number, revision: number) => void;

export function ParentalChrome(
  frame: ParentalChromeFrame,
  body: JSX.Element,
  cancel: CancelAction,
) {
  if (!frame.open || !frame.mount) return null;
  const { mount, revision, scale } = frame;
  return (
    <View testID="tsx-parental-chrome" style={{ flex: 1, gap: 8 }}>
      <Text
        testID="tsx-parental-heading"
        style={{
          color: PATINA_THEME.listText,
          fontFamily: "Roboto, sans-serif",
          fontSize: frame.headingTextSize,
          fontWeight: "600",
        }}
      >
        {frame.heading}
      </Text>
      {body}
      <View
        testID="parental-cancel"
        accessible
        role="button"
        accessibilityLabel={frame.cancelLabel}
        accessibilityState={{ disabled: frame.cancelDisabled }}
        disabled={frame.cancelDisabled}
        onPress={() => cancel(mount, revision)}
        style={{
          minHeight: Math.round(48 * scale),
          paddingHorizontal: Math.round(20 * scale),
          alignItems: "center",
          justifyContent: "center",
          borderRadius: 6,
          backgroundColor: frame.cancelFocused ? "#FFFFFF44" : "#FFFFFF2C",
          flexShrink: 0,
        }}
      >
        <Text
          style={{
            color: frame.cancelDisabled ? "#FFFFFF66" : PATINA_THEME.listText,
            fontFamily: "Roboto, sans-serif",
            fontSize: frame.buttonTextSize,
            fontWeight: "500",
          }}
        >
          {frame.cancelLabel}
        </Text>
      </View>
    </View>
  );
}
