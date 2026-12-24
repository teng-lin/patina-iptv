import { Text, View, type JSX } from "nsh";
import { OfferButton } from "./targets";
import type { Theme } from "./theme";
import type { Command } from "./ViewSDK";

/**
 * Give the action a sized slot. Supply the current host offer directly, e.g.
 * command={slot.select}. A new offer must have a fresh command identity.
 * Children replace the visible label and are presentation only. Keep secondary
 * actions in sibling slots. Focus and selection remain owned by the caller.
 */
export type ActionProps = Readonly<{
  theme: () => Theme;
  testID: string;
  label: () => string;
  command: () => Command | undefined;
  focused?: () => boolean;
  selected?: () => boolean;
  children?: JSX.Element;
}>;

function action(props: ActionProps, kind: "button" | "card" | "channel", playing?: () => boolean) {
  const theme = props.theme;
  const button = kind === "button";
  const card = kind === "card";
  const enabled = () => !!props.command();
  const selected = () => !!props.selected?.();
  const focusColor = () => theme().focusRing ?? theme().accent;
  // Keep the same space while a mark is off so programme columns stay aligned.
  function mark(state: "playing" | "selected", visible?: () => boolean) {
    if (!visible) return null;
    return (
      <View style={{ width: theme().bodySize + theme().gap, flexShrink: 0, justifyContent: "center" }}>
        {() => visible() ? (
          <Text testID={props.testID + "-" + state} style={{
            fontSize: theme().bodySize, textAlign: "center",
            color: theme()[state] ?? theme().accent,
          }}>{state === "playing" ? "▶" : "✓"}</Text>
        ) : null}
      </View>
    );
  }
  const content = props.children ?? (
    <View style={{
      flex: 1, minWidth: 0, justifyContent: card ? "flex-end" : "center",
      paddingHorizontal: button ? theme().gap : theme().inset,
      paddingBottom: card ? theme().gap : 0,
    }}>
      <Text style={{
        fontSize: card ? theme().titleSize : theme().bodySize,
        fontWeight: button || selected() ? "700" : "500",
        color: enabled() ? theme().text : theme().muted,
        textAlign: button ? "center" : "left",
        numberOfLines: button ? 1 : 2, textOverflow: "ellipsis",
      }}>{props.label()}</Text>
    </View>
  );
  return (
    <View
      testID={props.testID + "-surface"}
      hoverStyle={enabled() ? { backgroundColor: theme().hover } : undefined}
      activeStyle={enabled() ? { backgroundColor: theme().pressed } : undefined}
      focusWithinStyle={{ outlineWidth: 2, outlineColor: focusColor(), outlineOffset: -2 }}
      style={{
        flex: 1, minWidth: 0, minHeight: 0, overflow: "hidden",
        backgroundColor: theme().surface, borderRadius: theme().radius,
      }}
    >
      <OfferButton
        testID={props.testID}
        label={props.label}
        command={props.command}
        selected={props.selected}
      >
        {kind === "channel" && (playing || props.selected) ? (
          <View style={{ flex: 1, minWidth: 0, flexDirection: "row" }}>
            {mark("playing", playing)}
            {mark("selected", props.selected)}
            <View style={{ flex: 1, minWidth: 0, overflow: "hidden" }}>{content}</View>
          </View>
        ) : content}
      </OfferButton>
      {/* An inset ring keeps custom content, the hit area and the row pitch fixed. */}
      <View
        testID={props.focused?.() ? props.testID + "-focus" : undefined}
        accessibilityElementsHidden
        style={{
          position: "absolute", left: 0, right: 0, top: 0, bottom: 0, pointerEvents: "none",
          borderRadius: theme().radius, borderWidth: props.focused?.() ? 3 : 1,
          borderColor: props.focused?.() ? focusColor()
            : kind !== "channel" && selected() ? theme().accent : theme().border,
        }}
      />
    </View>
  );
}

export function Button(props: ActionProps) {
  return action(props, "button");
}

export function Card(props: ActionProps) {
  return action(props, "card");
}

/** Include localized playback status in label. Only supply selected for independent selection.
 * Each supplied state getter reserves bodySize + gap before the content, even when false. */
export function ChannelTile(props: ActionProps & { readonly playing?: () => boolean }) {
  return action(props, "channel", props.playing);
}

/**
 * Mount only while open. These panels provide labelled content and a stamped
 * close button. The host owns placement, modal isolation, Back and focus return.
 * Unlike action children, panel children can include interactive controls.
 */
export type PanelProps = Readonly<{
  theme: () => Theme;
  testID: string;
  title: () => string;
  close: () => Command | undefined;
  closeLabel?: () => string;
  closeFocused?: () => boolean;
  children?: JSX.Element;
}>;

function panel(props: PanelProps, drawer: boolean) {
  const theme = props.theme;
  return (
    <View
      testID={props.testID}
      role={drawer ? "navigation" : "dialog"}
      accessibilityLabel={props.title()}
      style={{
        flex: drawer ? 1 : undefined, flexShrink: 1, minWidth: 0, minHeight: 0,
        maxWidth: "100%", maxHeight: "100%", gap: theme().gap, padding: theme().inset,
        backgroundColor: drawer ? theme().background : theme().surface,
        borderColor: theme().border, borderWidth: 1, borderRadius: theme().radius,
      }}
    >
      <View style={{ flexDirection: "row", gap: theme().gap, alignItems: "center", flexShrink: 0 }}>
        <Text role="header" style={{
          flex: 1, minWidth: 0, fontSize: theme().titleSize, fontWeight: "700",
          color: theme().text, numberOfLines: 2, textOverflow: "ellipsis",
        }}>{props.title()}</Text>
        <View style={{ width: theme().target * 2, height: theme().target }}>
          <Button
            theme={theme}
            testID={props.testID + "-close"}
            command={props.close}
            label={props.closeLabel ?? (() => "Close")}
            focused={props.closeFocused}
          />
        </View>
      </View>
      {props.children}
    </View>
  );
}

export function Drawer(props: PanelProps) {
  return panel(props, true);
}

export function Dialog(props: PanelProps) {
  return panel(props, false);
}
