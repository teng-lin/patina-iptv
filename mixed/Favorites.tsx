import { View, nativeModule } from "nsh";
import type { FavoritesButton, FavoritesFrame } from "./native";
import { EditorButton } from "./EditorButton";
import { presentation } from "./Presentation";

const { FavoritesPilot } = nativeModule<typeof import("./native")>("patina/desktop");

function buttons(frame: FavoritesFrame, choices: readonly FavoritesButton[]) {
  const { surface, mount, revision, buttonSize, scale } = frame;
  const slots = choices.map(({ label, focused, action }) => () => (
    <EditorButton testID={focused ? "tsx-favorites-focused" : "tsx-favorites-button"}
      label={label} focused={focused} size={buttonSize} scale={scale}
      presentation="favorites" onPress={() => FavoritesPilot.send({ surface, mount, revision, action })} />
  ));
  return () => slots.map(render => render());
}

function header(frame: FavoritesFrame) {
  if (!frame.mount) return null;
  return presentation().DefaultFavoritesHeader({
    title: frame.title,
    hint: frame.hint,
    titleSize: frame.titleSize,
    captionSize: frame.captionSize,
    renderToolbar: buttons(frame, frame.toolbar),
  });
}

function menu(frame: FavoritesFrame) {
  const confirmation = frame.confirmation;
  if (!frame.mount || !confirmation) return null;
  return presentation().DefaultFavoritesMenu({
    title: confirmation.title,
    message: confirmation.message,
    scale: frame.scale,
    titleSize: frame.titleSize,
    bodySize: frame.bodySize,
    renderButtons: buttons(frame, confirmation.buttons),
  });
}

export function favoritesChrome(read: () => FavoritesFrame) {
  return {
    header: <View testID="tsx-favorites-header">{() => header(read())}</View>,
    menu: <View testID="tsx-favorites-menu">{() => menu(read())}</View>,
  };
}
