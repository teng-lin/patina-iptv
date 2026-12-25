import { Text, View } from "nsh";

import { revealAfterLayout } from "./SettingsPageView";
import { popups } from "./ScreenSlot";
import { PATINA_THEME } from "./settingsTheme";

export const EDITOR_FONT = "Roboto, sans-serif";

export function EditorButton(props: {
  testID: string;
  label: string;
  focused: boolean;
  disabled?: boolean;
  revealFocus?: boolean;
  size: number;
  scale: number;
  presentation: "favorites" | "organization";
  onPress: () => void;
}) {
  const favorites = props.presentation === "favorites";
  const look = favorites ? undefined : popups()?.look;
  const reveal = revealAfterLayout(props.revealFocus && props.focused ? "center" : undefined);
  return (
    <View testID={props.testID} ref={reveal.ref} onLayout={reveal.onLayout}
      accessible role="button" accessibilityLabel={props.label}
      accessibilityState={{ disabled: props.disabled ?? false }}
      onPress={() => { if (!props.disabled) props.onPress(); }}
      style={{
        minHeight: favorites ? Math.round(48 * props.scale) : 48 * props.scale,
        maxWidth: favorites ? "100%" : undefined,
        paddingHorizontal: (favorites ? 20 : 16) * props.scale,
        alignItems: favorites ? "center" : undefined,
        justifyContent: "center",
        borderRadius: look ? look.radius : favorites ? 6 : 6 * props.scale,
        backgroundColor: props.focused ? look?.focus ?? PATINA_THEME.focusedCell
          : look ? look.button : favorites ? "#FFFFFF2C" : PATINA_THEME.restingBg,
      }}>
      <Text style={{
        color: props.focused
          ? props.disabled ? PATINA_THEME.focusedDisabled : look?.focusText ?? PATINA_THEME.focusedText
          : props.disabled ? PATINA_THEME.disabledText : look?.text ?? PATINA_THEME.listText,
        fontFamily: EDITOR_FONT, fontSize: props.size,
        fontWeight: favorites ? "500" : undefined, textAlign: favorites ? "center" : undefined,
      }}>{props.label}</Text>
    </View>
  );
}
