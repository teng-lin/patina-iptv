import { View } from "nsh";
import { ChannelTile, createGuide, createTheme, type Guide } from "patina-sdk";

export const api = 5;
export const views = { guide: (frame: Guide) => mountedGuide(() => frame) };

export function mountedGuide(read: () => Guide) {
  const theme = createTheme(() => read().theme);
  const guide = createGuide(read);
  const first = guide.row(0);
  return (
    <View style={{ height: theme().target }}>
      {!guide.covered() && first.visible() ? (
        <ChannelTile theme={theme} testID="first" command={first.select}
          label={() => (first.playing() ? "Playing · " : "") + first.channel()}
          focused={first.focused} playing={first.playing} />
      ) : null}
    </View>
  );
}
