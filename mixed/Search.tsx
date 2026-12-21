import { Text, View } from "nsh";
import type { SearchHeaderFrame } from "./native";
import { PATINA_THEME } from "./settingsTheme";

type Press = (mount: number, revision: number) => void;

export function SearchControls(frame: SearchHeaderFrame, clear: Press, close: Press) {
  const { mount, revision, scale, buttonTextSize } = frame;
  const button = (id: string, label: string, press: Press) => (
    <View testID={id} accessible role="button" accessibilityLabel={label}
      onPress={() => press(mount, revision)}
      style={{
        minHeight: Math.round(48 * scale), maxWidth: "100%",
        paddingHorizontal: 20 * scale, alignItems: "center",
        justifyContent: "center", borderRadius: 6, backgroundColor: "#FFFFFF2C",
      }}>
      <Text style={{
        color: PATINA_THEME.listText, fontFamily: "Roboto, sans-serif",
        fontSize: buttonTextSize, fontWeight: "500", maxWidth: "100%", textAlign: "center",
      }}>{label}</Text>
    </View>
  );
  if (!mount || !frame.clear) return null;
  return (
    <View style={{ flexDirection: "row", gap: 8 * scale }}>
      {button("tsx-search-clear", frame.clear, clear)}
      {frame.close ? button("tsx-search-close", frame.close, close) : null}
    </View>
  );
}

export function SearchStatus(frame: SearchHeaderFrame) {
  if (!frame.status) return null;
  return (
    <View testID="tsx-search-status">
      <Text style={{
        color: "#FFFFFFC4", fontFamily: "Roboto, sans-serif",
        fontSize: frame.captionTextSize, numberOfLines: frame.compact ? 2 : 1,
      }}>
        {frame.status}
      </Text>
    </View>
  );
}
