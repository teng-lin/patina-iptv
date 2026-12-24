import { Scroll, View, nativeModule } from "nsh";
import type { ChooserFrame } from "./native";
import { presentation } from "./Presentation";

const { ChooserPilot } = nativeModule<typeof import("./native")>("patina/desktop");

export function chooserSlot(read: () => ChooserFrame, leave: boolean) {
  return (
    <View testID="tsx-chooser-items" style={{ flex: 1, minHeight: 0 }}>
      <Scroll testID={leave ? "leave-items" : "chooser-items"} style={{ flex: 1, minHeight: 0 }}>
        {() => {
          const { surface, mount, revision, rows, rowHeight, rowGap, rowInset, fontSize } = read();
          if (!mount) return null;
          return presentation().DefaultChooser({
            rowHeight, rowGap, rowInset, fontSize,
            rows: rows.map(({ index, label, checked, disabled, focused, isAction }) => ({
              label, checked, disabled, focused, isAction,
              onPress: disabled ? undefined : () => ChooserPilot.select({
                surface, mount, revision, index, leave,
              }),
            })),
          });
        }}
      </Scroll>
    </View>
  );
}
