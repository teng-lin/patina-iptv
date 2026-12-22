import { Text } from "nsh";
import type { MessageStyle } from "./native";

// Rust owns the alert, placement and lifetime of every passive toast.
export function PassiveToastBubble(text: string, style: MessageStyle, testID: string) {
  return (
    <Text testID={testID} style={{
      maxWidth: "100%", paddingHorizontal: 18 * style.scale, paddingVertical: 12 * style.scale,
      borderRadius: style.radius, backgroundColor: "#000000C0", color: style.textColor,
      fontFamily: style.fontFamily, fontSize: style.bodySize, pointerEvents: "none",
    }}>{text}</Text>
  );
}
