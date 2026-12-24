import { Text, View } from "nsh";

export interface DefaultActionToastProps {
  text: string;
  scale: number;
  bodySize: number;
  fontFamily: string;
  textColor: string;
  radius: number;
  targetSize: number;
  label: string;
  selected: boolean;
  focusable: boolean;
  background: string;
  foreground: string;
  hover: string;
  onPress: () => void;
}

export function DefaultActionToast(props: DefaultActionToastProps) {
  const { text, scale, bodySize, fontFamily, textColor, radius, targetSize } = props;
  const { label, selected, focusable, background, foreground, hover, onPress } = props;
  const body = { fontSize: bodySize, fontFamily, color: textColor };
  return (
    <View
      testID="toast-bubble"
      style={{
        maxWidth: "100%", minHeight: targetSize, flexDirection: "row", alignItems: "center",
        paddingLeft: 14 * scale, paddingRight: 4 * scale, paddingVertical: 4 * scale,
        gap: 12 * scale, backgroundColor: "#000000E8", borderRadius: radius, pointerEvents: "box-none",
      }}
    >
      <Text style={{ ...body, flexShrink: 1, paddingVertical: 8 * scale }}>{text}</Text>
      <View
        testID="toast-action"
        role="button"
        accessible
        accessibilityLabel={label}
        accessibilityState={{ selected }}
        focusable={focusable}
        onPress={onPress}
        hoverStyle={{ backgroundColor: hover }}
        style={{
          minWidth: targetSize, minHeight: targetSize, paddingHorizontal: 10 * scale,
          borderRadius: radius, backgroundColor: background, alignItems: "center",
          justifyContent: "center", cursor: "pointer",
        }}
      >
        <Text style={{ ...body, color: foreground, fontWeight: "500" }}>{label}</Text>
      </View>
    </View>
  );
}
