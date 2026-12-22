// Non-sensitive AirPlay PIN prompt chrome rendered around the native masked PIN input.
// Credentials, PIN characters, pairing state, and OS dialogs stay native in Rust.
import { Text, View } from "nsh";
import type { JSX } from "nsh";
import type { CastPairingFrame } from "./native";
import { PATINA_THEME } from "./settingsTheme";

type Action = (mount: number, revision: number) => void;

export function CastPairing(
  frame: CastPairingFrame,
  pinInput: JSX.Element,
  cancel: Action,
  submit: Action,
) {
  if (!frame.open || !frame.mount) return null;
  const { mount, revision, scale } = frame;
  const button = (id: string, label: string, press: Action) => (
    <View
      testID={id}
      accessible
      role="button"
      accessibilityLabel={label}
      onPress={() => press(mount, revision)}
      style={{
        minHeight: Math.round(48 * scale),
        paddingHorizontal: Math.round(20 * scale),
        alignItems: "center",
        justifyContent: "center",
        borderRadius: 6,
        backgroundColor: "#FFFFFF2C",
      }}
    >
      <Text
        style={{
          color: PATINA_THEME.listText,
          fontFamily: "Roboto, sans-serif",
          fontSize: frame.buttonTextSize,
          fontWeight: "500",
        }}
      >
        {label}
      </Text>
    </View>
  );

  return (
    <View
      testID="tsx-cast-pairing-card"
      style={{ gap: Math.round(14 * scale) }}
    >
      <Text
        testID="tsx-cast-pairing-title"
        style={{
          color: PATINA_THEME.listText,
          fontFamily: "Roboto, sans-serif",
          fontSize: frame.titleTextSize,
          fontWeight: "600",
        }}
      >
        {frame.title}
      </Text>
      <Text
        testID="tsx-cast-pairing-body"
        style={{
          color: "#FFFFFFC4",
          fontFamily: "Roboto, sans-serif",
          fontSize: frame.bodyTextSize,
        }}
      >
        {frame.body}
      </Text>
      {pinInput}
      <View
        style={{
          flexDirection: "row",
          gap: Math.round(12 * scale),
          justifyContent: "flex-end",
        }}
      >
        {button("tsx-cast-pairing-cancel", frame.cancelLabel, cancel)}
        {button("tsx-cast-pairing-submit", frame.submitLabel, submit)}
      </View>
    </View>
  );
}
