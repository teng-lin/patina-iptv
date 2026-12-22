import { nativeModule, Text, View } from "nsh";
import type { MultiviewMenuFrame } from "./native";
import { PATINA_THEME } from "./settingsTheme";

const { MultiviewPilot } = nativeModule<typeof import("./native")>("patina/desktop");

export function MultiviewMenu(frame: MultiviewMenuFrame) {
  if (!frame.mount) return null;
  const { mount, version } = frame;
  const send = (action: number) => MultiviewPilot.send({ mount, version, action });
  return frame.labels.map((label, action) => {
    const focused = action === frame.focused;
    return (
      <View
        accessible
        role="menuitem"
        accessibilityLabel={label}
        accessibilityState={{ selected: focused }}
        onPress={() => { void send(action); }}
        hoverStyle={{ backgroundColor: PATINA_THEME.restingBg }}
        style={{
          height: frame.rowHeight,
          marginVertical: frame.rowGap,
          paddingHorizontal: frame.rowInset,
          borderRadius: frame.radius,
          justifyContent: "center",
          backgroundColor: focused ? PATINA_THEME.focusedCell : "transparent",
        }}
      >
        <Text style={{
          color: focused ? PATINA_THEME.focusedText : PATINA_THEME.listText,
          fontFamily: "Roboto, sans-serif",
          fontSize: frame.textSize,
          numberOfLines: 1,
        }}>{label}</Text>
      </View>
    );
  });
}
