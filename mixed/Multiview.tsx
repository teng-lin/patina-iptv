import { nativeModule, Image, Text, View } from "nsh";
import type { MultiviewControlsFrame, MultiviewMenuFrame } from "./native";
import { PATINA_THEME } from "./settingsTheme";

const { MultiviewPilot } = nativeModule<typeof import("./native")>("patina/desktop");

// Rust places this content in the toolbar, hint, or current tile's action row.
export function MultiviewControls(frame: MultiviewControlsFrame) {
  const { mount, version, size, radius, textSize, background, mutedText, hint, limit } = frame;
  if (hint) {
    return (
      <Text testID="tsx-multiview-hint" style={{
        paddingHorizontal: 14,
        paddingVertical: 5,
        borderRadius: radius,
        backgroundColor: background,
        color: mutedText,
        fontSize: textSize,
        pointerEvents: "none",
      }}>{hint}</Text>
    );
  }
  const send = (action: number) => MultiviewPilot.sendControl({ mount, version, action });
  return (
    <View
      testID={size ? "tsx-multiview-tile-actions" : "tsx-multiview-toolbar"}
      style={{ flexDirection: "row", alignItems: "center", gap: size ? 6 : 8, pointerEvents: "box-none" }}
    >
      {limit ? <Text style={{ paddingHorizontal: 10, color: mutedText, fontSize: textSize }}>{limit}</Text> : null}
      {frame.buttons.map((button) => (
        <View
          testID={button.id}
          accessible
          role="button"
          accessibilityLabel={button.label}
          onPress={() => { void send(button.action); }}
          hoverStyle={{ backgroundColor: size ? "#ffffff42" : "#ffffff2c" }}
          style={size ? {
            width: size,
            height: size,
            borderRadius: size / 2,
            alignItems: "center",
            justifyContent: "center",
            backgroundColor: background,
          } : {
            paddingHorizontal: 16,
            paddingVertical: 8,
            borderRadius: radius,
            backgroundColor: "#ffffff16",
          }}
        >
          {size ? (
            <Image
              accessible={false}
              src={`data:image/svg+xml,${encodeURIComponent(button.icon)}`}
              style={{ width: size / 2, height: size / 2 }}
            />
          ) : <Text style={{ color: "#ffffff", fontSize: textSize }}>{button.text}</Text>}
        </View>
      ))}
    </View>
  );
}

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
