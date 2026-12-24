import { Image, Text, View } from "nsh";
import { PATINA_THEME } from "./DefaultTheme";

export interface DefaultMultiviewControlsProps {
  size: number;
  radius: number;
  textSize: number;
  background: string;
  mutedText: string;
  hint: string;
  limit: string;
  buttons: readonly {
    testID: string;
    label: string;
    text: string;
    icon: string;
    onPress: () => void;
  }[];
}

export function DefaultMultiviewControls(props: DefaultMultiviewControlsProps) {
  const { size, radius, textSize, background, mutedText, hint, limit, buttons } = props;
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
  return (
    <View
      testID={size ? "tsx-multiview-tile-actions" : "tsx-multiview-toolbar"}
      style={{ flexDirection: "row", alignItems: "center", gap: size ? 6 : 8, pointerEvents: "box-none" }}
    >
      {limit ? <Text style={{ paddingHorizontal: 10, color: mutedText, fontSize: textSize }}>{limit}</Text> : null}
      {buttons.map((button) => (
        <View
          testID={button.testID}
          accessible
          role="button"
          accessibilityLabel={button.label}
          onPress={button.onPress}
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

export interface DefaultMultiviewMenuProps {
  rowHeight: number;
  rowGap: number;
  rowInset: number;
  radius: number;
  textSize: number;
  rows: readonly {
    label: string;
    focused: boolean;
    onPress: () => void;
  }[];
}

export function DefaultMultiviewMenu(props: DefaultMultiviewMenuProps) {
  return props.rows.map(({ label, focused, onPress }) => {
    return (
      <View
        accessible
        role="menuitem"
        accessibilityLabel={label}
        accessibilityState={{ selected: focused }}
        onPress={onPress}
        hoverStyle={{ backgroundColor: PATINA_THEME.restingBg }}
        style={{
          height: props.rowHeight,
          marginVertical: props.rowGap,
          paddingHorizontal: props.rowInset,
          borderRadius: props.radius,
          justifyContent: "center",
          backgroundColor: focused ? PATINA_THEME.focusedCell : "transparent",
        }}
      >
        <Text style={{
          color: focused ? PATINA_THEME.focusedText : PATINA_THEME.listText,
          fontFamily: "Roboto, sans-serif",
          fontSize: props.textSize,
          numberOfLines: 1,
        }}>{label}</Text>
      </View>
    );
  });
}
