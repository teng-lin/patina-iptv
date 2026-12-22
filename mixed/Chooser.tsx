import { Scroll, Text, View, nativeModule, type ViewRef } from "nsh";
import type { ChooserChoice, ChooserFrame } from "./native";
import { PATINA_THEME } from "./settingsTheme";

const { ChooserPilot } = nativeModule<typeof import("./native")>("patina/desktop");

function choice(frame: ChooserFrame, row: ChooserChoice, leave: boolean) {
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
      onPress={row.disabled ? undefined : () => ChooserPilot.select({
        surface: frame.surface, mount: frame.mount, revision: frame.revision,
        index: row.index, leave,
      })}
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

export function chooserSlot(read: () => ChooserFrame, leave: boolean) {
  return (
    <View testID="tsx-chooser-items" style={{ flex: 1, minHeight: 0 }}>
      <Scroll testID={leave ? "leave-items" : "chooser-items"} style={{ flex: 1, minHeight: 0 }}>
        {() => {
          const frame = read();
          return frame.mount ? frame.rows.map((row) => choice(frame, row, leave)) : null;
        }}
      </Scroll>
    </View>
  );
}
