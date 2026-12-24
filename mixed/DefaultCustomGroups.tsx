import { Scroll, Text, View, type ViewRef } from "nsh";

export type DefaultCustomGroupsAction = Readonly<{
  id: string;
  label: string;
  focused: boolean;
  background: string;
  color: string;
  ref?: (node: ViewRef | null) => void;
  onLayout?: () => void;
  onPress?: () => void;
}>;

export type DefaultCustomGroupsProps = Readonly<{
  title: string;
  caption: string;
  status: string;
  summary: string;
  close?: string | null;
  font: string;
  titleSize: number;
  captionSize: number;
  bodySize: number;
  summarySize: number;
  itemSize: number;
  buttonSize: number;
  gap: number;
  rowHeight: number;
  rowMargin: number;
  rowPadding: number;
  actionsHeight: number;
  closeHeight: number;
  closePadding: number;
  closeBackground: string;
  radius: number;
  text: string;
  secondary: string;
  disabled: boolean;
  onClose?: () => void;
  actions: readonly DefaultCustomGroupsAction[];
}>;

/** The host binds commands and reveals the focused row after layout. */
export function DefaultCustomGroups(props: DefaultCustomGroupsProps) {
  const { disabled } = props;
  const font = { fontFamily: props.font, color: props.text };
  const secondary = { fontFamily: props.font, color: props.secondary };
  return (
    <View testID="tsx-custom-groups" style={{ gap: props.gap }}>
      <View style={{ flexDirection: "row", alignItems: "center", gap: props.gap }}>
        <Text style={{ ...font, fontSize: props.titleSize, flex: 1, numberOfLines: 1 }}>{props.title}</Text>
        {props.close ? (
          <View testID="custom-groups-close" accessible role="button" accessibilityLabel={props.close}
            accessibilityState={{ disabled }} onPress={disabled ? undefined : props.onClose} style={{
              minHeight: props.closeHeight, paddingHorizontal: props.closePadding, maxWidth: "100%",
              alignItems: "center", justifyContent: "center", borderRadius: props.radius,
              backgroundColor: props.closeBackground,
            }}>
            <Text style={{ ...font, fontSize: props.buttonSize, fontWeight: "500" }}>{props.close}</Text>
          </View>
        ) : null}
      </View>
      <Text style={{ ...secondary, fontSize: props.captionSize }}>{props.caption}</Text>
      <Text style={{ ...secondary, fontSize: props.bodySize }}>{props.status}</Text>
      <Text style={{ ...secondary, fontSize: props.summarySize }}>{props.summary}</Text>
      <Scroll style={{ height: props.actionsHeight }}>
        {props.actions.map((row) => (
          <View testID={row.id} ref={row.ref} onLayout={row.onLayout}
            accessible role="button" accessibilityLabel={row.label}
            accessibilityState={{ selected: row.focused, disabled }} onPress={disabled ? undefined : row.onPress}
            style={{
              height: props.rowHeight, marginVertical: props.rowMargin, paddingHorizontal: props.rowPadding,
              borderRadius: props.radius, justifyContent: "center", backgroundColor: row.background,
            }}>
            <Text style={{ ...font, color: row.color, fontSize: props.itemSize, numberOfLines: 1 }}>{row.label}</Text>
          </View>
        ))}
      </Scroll>
    </View>
  );
}
