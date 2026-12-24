import { Text, View, type JSX } from "nsh";
import { PATINA_THEME } from "./DefaultTheme";

const EDITOR_FONT = "Roboto, sans-serif";
const SECONDARY = "#FFFFFFC4";

export interface DefaultFavoritesHeaderProps {
  title: string;
  hint: string;
  titleSize: number;
  captionSize: number;
  renderToolbar: () => JSX.Element[];
}

export interface DefaultFavoritesMenuProps {
  title: string;
  message: string;
  scale: number;
  titleSize: number;
  bodySize: number;
  renderButtons: () => JSX.Element[];
}

export function DefaultFavoritesHeader(props: DefaultFavoritesHeaderProps) {
  return (
    <View style={{ gap: 12 }}>
      <View style={{ flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: 12 }}>
        <Text style={{
          flexGrow: 1, minWidth: 0, color: PATINA_THEME.listText,
          fontFamily: EDITOR_FONT, fontSize: props.titleSize,
        }}>{props.title}</Text>
        <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 12, maxWidth: "100%" }}>
          {props.renderToolbar()}
        </View>
      </View>
      <Text style={{ color: SECONDARY, fontFamily: EDITOR_FONT, fontSize: props.captionSize }}>
        {props.hint}
      </Text>
    </View>
  );
}

export function DefaultFavoritesMenu(props: DefaultFavoritesMenuProps) {
  return (
    <View style={{ gap: 14 * props.scale }}>
      <Text style={{
        color: PATINA_THEME.listText, fontFamily: EDITOR_FONT, fontSize: props.titleSize, numberOfLines: 1,
      }}>{props.title}</Text>
      <Text style={{ color: SECONDARY, fontFamily: EDITOR_FONT, fontSize: props.bodySize }}>
        {props.message}
      </Text>
      {props.renderButtons()}
    </View>
  );
}
