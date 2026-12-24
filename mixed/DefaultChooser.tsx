import { Text, View, type ViewRef } from "nsh";
import { PATINA_THEME } from "./DefaultTheme";

export interface DefaultChooserRow {
  label: string;
  checked: boolean;
  disabled: boolean;
  focused: boolean;
  isAction: boolean;
  onPress?: () => void;
}

export interface DefaultChooserProps {
  rows: readonly DefaultChooserRow[];
  rowHeight: number;
  rowGap: number;
  rowInset: number;
  fontSize: number;
}

export function DefaultChooser(props: DefaultChooserProps) {
  return props.rows.map((row) => choice(props, row));
}

function choice(frame: DefaultChooserProps, row: DefaultChooserRow) {
  let node: ViewRef | null = null;
  const reveal = () => {
    if (row.focused) node?.reveal({ vertical: "center", animated: false });
  };
  return (
    <View
      ref={(current) => { node = current; reveal(); }}
      onLayout={reveal}
      testID={row.focused ? "tsx-chooser-focused" : "tsx-chooser-row"}
      accessible
      role={row.isAction ? "button" : "option"}
      accessibilityLabel={row.label}
      accessibilityState={{
        checked: row.isAction ? undefined : row.checked,
        selected: row.checked,
        disabled: row.disabled,
      }}
      onPress={row.disabled ? undefined : row.onPress}
      style={{
        height: frame.rowHeight, flexShrink: 0, marginVertical: frame.rowGap,
        paddingHorizontal: frame.rowInset, justifyContent: "center", borderRadius: 6,
        backgroundColor: row.focused ? PATINA_THEME.focusedCell : "transparent",
      }}
    >
      <Text style={{
        fontFamily: "Roboto, sans-serif", fontSize: frame.fontSize, numberOfLines: 1,
        color: row.focused ? PATINA_THEME.focusedText : PATINA_THEME.listText,
      }}>{(row.checked ? "✓  " : "    ") + row.label}</Text>
    </View>
  );
}
