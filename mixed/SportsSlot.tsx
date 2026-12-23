import {installScreens} from "./ScreenSlot";
import { installSurface } from "./SurfaceSlot";
import { View } from "nsh";
import { Spotlight } from "./Spotlight";
import type { Screen } from "./SlotSDK";
type Extension =
  | { api: 1; geometry: string; render: typeof Spotlight }
  | {
      api: 2;
      geometry: "cards" | "list" | "rows";
      render: (screen: Screen) => ReturnType<typeof View>;
    };
let plugin: Extension | undefined;
import("./Plugin")
  .then((module) => {
    installSurface(module);
    installScreens(module);
    const loaded = module as unknown as {api: number; sports?: Extension};
    const candidate = loaded.api === 5 ? loaded.sports : module as unknown as Extension;
    if (!candidate) return;
    if (
      (candidate.api === 1 || candidate.api === 2) &&
      typeof candidate.render === "function"
    )
      plugin = candidate;
  })
  .catch(() => {
    /* Host view remains available. */
  });
export function sportsSlot(...args: Parameters<typeof Spotlight>) {
  const [panel, send] = args;
  const t = panel.spotlight;
  const expected =
    t?.board || (t?.timeline ? "lanes" : t?.matchday ? "grid" : "rail");
  const active = plugin;
  if (active && t && active.geometry === expected) {
    try {
      if (
        active.api === 2 &&
        panel.rail.visible &&
        (panel.rail.expanded || panel.tabsFocused)
      )
        return Spotlight(...args);
      const view =
        active.api === 1
          ? active.render(...args)
          : active.render(
              Object.freeze({
                games: Object.freeze(
                  panel.events.map((game) =>
                    Object.freeze({
                      slotRow: game.slotRow,
                      slotCol: game.slotCol,
                      id: game.id,
                      title: game.title,
                      competition: game.competition,
                      active: game.active,
                      live: game.live,
                      followed: game.followed,
                      feedCount: game.feedCount,
                      startLabel: game.startLabel,
                      watch: () =>
                        send(game.live ? game.action : game.detailsAction),
                      details: () => send(game.detailsAction),
                    }),
                  ),
                ),
                width: t.width,
                height: t.height,
                columns: t.columns,
                main: t.main,
                background: t.window,
                panel: t.panel,
                accent: t.accent,
                back: () => send(panel.back),
              }),
            );
      if (view)
        return (
          <View testID="sports-plugin" style={{ flex: 1 }}>
            {view}
          </View>
        );
    } catch {
      plugin = undefined;
    }
  }
  return (
    <View testID="sports-built-in" style={{ flex: 1 }}>
      {Spotlight(...args)}
    </View>
  );
}
