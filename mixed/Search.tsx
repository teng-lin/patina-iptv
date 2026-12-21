import { Text, View } from "nsh";
import type { SearchClearFrame } from "./native";

export function Search(
  frame: SearchClearFrame,
  clear: (mount: number, revision: number) => void,
) {
  const {mount, revision, label} = frame;
  if (mount === 0) return null;
  return (
    <View testID="tsx-search-clear" accessible role="button" accessibilityLabel={label}
      onPress={() => clear(mount, revision)}
      style={{ minHeight: 48, paddingHorizontal: 20, alignItems: "center",
        justifyContent: "center", borderRadius: 6, backgroundColor: "#FFFFFF2C" }}>
      <Text style={{ color: "#E8EDF0", fontSize: 16, fontWeight: "500" }}>{label}</Text>
    </View>
  );
}
