import { Text, View, type JSX } from "nsh";
import { backRowOffset, PATINA_THEME } from "./DefaultTheme";

const EDITOR_FONT = "Roboto, sans-serif";

export interface DefaultOrganizationHeaderProps {
  title: string;
  scope: string;
  caption: string;
  empty: string;
  visibility: string;
  screen: boolean;
  inline: boolean;
  covered: boolean;
  scale: number;
  titleSize: number;
  buttonSize: number;
  captionSize: number;
  /** The top-left arrow. */
  renderClose?: () => JSX.Element;
}

export interface DefaultOrganizationControlsProps {
  scale: number;
  panel: boolean;
  hasVisibility: boolean;
  renderButtons: () => JSX.Element[];
}

export function DefaultOrganizationHeader(props: DefaultOrganizationHeaderProps) {
  const scale = props.scale;
  return <View testID="tsx-organization-header" accessibilityElementsHidden={props.covered} style={{ gap: (props.screen ? 12 : 4) * scale }}>
    <View style={{ flexDirection: "row", alignItems: "center", gap: 12 * scale,
      ...(props.renderClose ? backRowOffset(scale) : {}) }}>
      {props.renderClose?.()}
      <Text style={{ flex: 1, fontFamily: EDITOR_FONT, fontSize: props.inline ? props.buttonSize : props.titleSize, color: PATINA_THEME.listText }}>{props.title}</Text>
    </View>
    {props.scope ? <Text style={{ fontFamily: EDITOR_FONT, fontSize: props.buttonSize, color: PATINA_THEME.listText }}>{props.scope}</Text> : null}
    {props.caption ? <Text style={{ fontFamily: EDITOR_FONT, fontSize: props.captionSize, color: PATINA_THEME.secondaryText }}>{props.caption}</Text> : null}
    {props.empty ? <Text style={{ fontFamily: EDITOR_FONT, fontSize: props.buttonSize, color: PATINA_THEME.listText }}>{props.empty}</Text> : null}
    {props.visibility ? <Text style={{ textAlign: "right", fontFamily: EDITOR_FONT, fontSize: props.captionSize, color: PATINA_THEME.secondaryText }}>{props.visibility}</Text> : null}
  </View>;
}

export function DefaultOrganizationControls(props: DefaultOrganizationControlsProps) {
  return <View testID="tsx-organization-controls" style={{ flexDirection: "row", gap: 6 * props.scale,
    justifyContent: props.panel ? "space-between" : props.hasVisibility ? "flex-start" : "flex-end" }}>
    {props.renderButtons()}
  </View>;
}
