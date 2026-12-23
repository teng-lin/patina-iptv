import { cleanup, View, type JSX } from "nsh";
import type { Command } from "./ViewSDK";

export type OfferButtonProps = {
  command: () => Command | undefined;
  label: () => string;
  selected?: () => boolean;
  testID: string;
  children?: JSX.Element;
};

/**
 * Place in a sized parent. The button fills its slot and owns its accessible
 * label. Children are presentation only. Put separate actions beside it.
 * Pass the offer accessor directly (command={slot.select}). Each new offer
 * needs a fresh command identity, even if the text and position are unchanged.
 */
export function OfferButton(props: OfferButtonProps) {
  return (
    <View style={{ flex: 1, minWidth: 0, minHeight: 0 }}>
      <View accessibilityElementsHidden style={{ flex: 1, pointerEvents: "none" }}>
        {props.children}
      </View>
      <Each of={[props.command()]} key={(command) => command}>
        {(item) => {
          const offered = item();
          let live = true;
          cleanup(() => { live = false; });
          const press = () => {
            if (live && offered && props.command() === offered) offered();
          };
          return (
            <View
              testID={props.testID}
              accessible
              role="button"
              accessibilityLabel={props.label()}
              accessibilityState={{ disabled: !offered, selected: props.selected?.() }}
              onPress={offered ? press : undefined}
              style={{ position: "absolute", top: 0, bottom: 0, left: 0, right: 0 }}
            />
          );
        }}
      </Each>
    </View>
  );
}
