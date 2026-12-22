import { Text, View, nativeModule } from "nsh";
import type { FavoritesButton, FavoritesFrame } from "./native";
import { EDITOR_FONT, EditorButton } from "./EditorButton";
import { PATINA_THEME } from "./settingsTheme";

const { FavoritesPilot } = nativeModule<typeof import("./native")>("patina/desktop");
const SECONDARY = "#FFFFFFC4";

function button(frame: FavoritesFrame, choice: FavoritesButton) {
  return <EditorButton testID={choice.focused ? "tsx-favorites-focused" : "tsx-favorites-button"}
    label={choice.label} focused={choice.focused} size={frame.buttonSize} scale={frame.scale}
    presentation="favorites" onPress={() => FavoritesPilot.send({
      surface: frame.surface, mount: frame.mount, revision: frame.revision, action: choice.action,
    })} />;
}

function header(frame: FavoritesFrame) {
  if (!frame.mount) return null;
  return (
    <View style={{ gap: 12 }}>
      <View style={{ flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: 12 }}>
        <Text style={{
          flexGrow: 1, minWidth: 0, color: PATINA_THEME.listText,
          fontFamily: EDITOR_FONT, fontSize: frame.titleSize,
        }}>{frame.title}</Text>
        <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 12, maxWidth: "100%" }}>
          {frame.toolbar.map((choice) => button(frame, choice))}
        </View>
      </View>
      <Text style={{ color: SECONDARY, fontFamily: EDITOR_FONT, fontSize: frame.captionSize }}>
        {frame.hint}
      </Text>
    </View>
  );
}

function menu(frame: FavoritesFrame) {
  const confirmation = frame.confirmation;
  if (!frame.mount || !confirmation) return null;
  return (
    <View style={{ gap: 14 * frame.scale }}>
      <Text style={{
        color: PATINA_THEME.listText, fontFamily: EDITOR_FONT, fontSize: frame.titleSize, numberOfLines: 1,
      }}>{confirmation.title}</Text>
      <Text style={{ color: SECONDARY, fontFamily: EDITOR_FONT, fontSize: frame.bodySize }}>
        {confirmation.message}
      </Text>
      {confirmation.buttons.map((choice) => button(frame, choice))}
    </View>
  );
}

export function favoritesChrome(read: () => FavoritesFrame) {
  return {
    header: <View testID="tsx-favorites-header">{() => header(read())}</View>,
    menu: <View testID="tsx-favorites-menu">{() => menu(read())}</View>,
  };
}
