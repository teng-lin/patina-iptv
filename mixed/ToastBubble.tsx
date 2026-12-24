import type { MessageStyle } from "./native";
import { presentation } from "./Presentation";

// Rust owns the alert, placement and lifetime of every passive toast.
export function PassiveToastBubble(text: string, style: MessageStyle, testID: string) {
  const { scale, bodySize, fontFamily, textColor, radius } = style;
  return presentation().DefaultToast({ text, testID, scale, bodySize, fontFamily, textColor, radius });
}
