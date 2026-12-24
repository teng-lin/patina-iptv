import { Text } from "nsh";

export interface DefaultToastProps {
  text: string;
  testID: string;
  scale: number;
  bodySize: number;
  fontFamily: string;
  textColor: string;
  radius: number;
}

/** A passive message that lets pointer input reach the view underneath. */
export function DefaultToast(props: DefaultToastProps) {
  const { text, testID, scale, bodySize, fontFamily, textColor, radius } = props;
  return (
    <Text testID={testID} style={{
      maxWidth: "100%", paddingHorizontal: 18 * scale, paddingVertical: 12 * scale,
      borderRadius: radius, backgroundColor: "#000000C0", color: textColor,
      fontFamily, fontSize: bodySize, pointerEvents: "none",
    }}>{text}</Text>
  );
}
