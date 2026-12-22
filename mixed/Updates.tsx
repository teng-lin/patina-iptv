import { Text } from "nsh";
import type { UpdatesNotesFrame } from "./native";

// The surrounding Rust panel retains scroll position and owns every action.
export function Updates(frame: UpdatesNotesFrame) {
  if (frame.mount === 0) return null;
  return (
    <Text
      style={{
        width: "100%",
        fontSize: frame.fontSize,
        fontFamily: frame.fontFamily,
        color: frame.color,
        textAlign: "left",
      }}
    >
      {frame.notes}
    </Text>
  );
}
