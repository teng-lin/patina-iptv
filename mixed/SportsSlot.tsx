import { installPresentation } from "./Presentation";
import { startGallery } from "./GuideGallery";
import { guides } from "./BundledGuides";
import { restoreNews } from "./NewsSetting";
import {installScreens} from "./ScreenSlot";
import { installSurface } from "./SurfaceSlot";
import { liveSender } from "./slotCommands";
import { effect, nativeModule, signal, untracked, View } from "nsh";
import { pluginReloader, type Hooks } from "./PluginReload";
import { Spotlight } from "./Spotlight";
import type { Screen } from "./SlotSDK";
type Extension =
  | { api: 1; geometry: string; render: typeof Spotlight }
  | {
      api: 2;
      geometry: "cards" | "list" | "rows";
      render: (screen: Screen) => ReturnType<typeof View>;
    };
// NSH's chunk import. Only a debug host started for reload answers these names.
declare const __nsh_import: (id: string, needs: string[]) => Promise<unknown>;
let plugin: Extension | undefined;
// A fresh identity also fences reinstalling the same package.
let registration = {};
let hooks: Hooks | undefined;
const redraw = signal(0);
let revision = 0;

function sportsExtension(module: unknown) {
  const loaded = module as { api: number; sports?: Extension };
  const candidate = loaded.api === 5 ? loaded.sports : module as Extension;
  if (
    candidate &&
    (candidate.api === 1 || candidate.api === 2) &&
    typeof candidate.render === "function"
  )
    return candidate;
}

/** Replaces every surface of the local package, or throws and changes none. */
export function installPlugin(module: unknown, reload?: Hooks) {
  const sports = sportsExtension(module);
  installScreens(module, reload);
  installSurface(module);
  plugin = sports;
  registration = {};
  hooks = reload;
  redraw.set(++revision);
}

/** Offers the reviewed guides inside this bundle, once the host says that this
 * device has a choice. A TV has not: its saved choice is neither read nor written. */
async function bundledGuides() {
  if (!guides.length) return;
  const { SettingsBridge } = nativeModule<typeof import("./native")>("patina/desktop");
  const offered = await SettingsBridge.layoutsOffered();
  let started = false;
  effect(() => {
    if (started || !offered()) return;
    started = true;
    untracked(startBundledGuides);
  });
}

function startBundledGuides() {
  const entries = guides.map(({ load: _, ...guide }) => ({ ...guide, installed: true, bundled: true }));
  void startGallery(async (id) => {
    if (id === "index") return { entries };
    const guide = guides.find((g) => g.id === id);
    if (!guide) throw Error("Unknown bundled guide");
    return guide.load();
  }, installPlugin).catch(() => { console.warn("Bundled guides unavailable"); });
}

import("./Plugin")
  .then((module) => {
    const startup = module as { api: number; presentation?: unknown };
    if (startup.api === 7) {
      try {
        installPresentation(Object.getOwnPropertyDescriptor(startup, "presentation")?.value);
      } catch {
        console.warn("Incompatible Default presentation. Rebuild the package with the matching SDK. Using built-in views.");
      }
      return;
    }
    installPlugin(module);
    if ((module as { gallery?: boolean }).gallery) {
      void restoreNews();
      void startGallery((id, local) => __nsh_import(`Gallery-${local ? "cached-" : ""}${id}.js`, []), installPlugin)
        .catch(() => { console.warn("Guide gallery unavailable"); });
      return;
    }
    if (startup.api === 0) return bundledGuides();
    if (startup.api !== 5) return;
    void pluginReloader({
      load: (build) => __nsh_import(`PluginReload-${build}.js`, []),
      install: installPlugin,
      report: (build, outcome) => console.info(`plugin reload ${build}: ${outcome}`),
    }, module)();
  })
  // A split bundle has no Plugin chunk unless a debug host adds one.
  .catch(bundledGuides)
  .catch(() => { console.warn("Bundled guides unavailable"); });
export function sportsSlot(...args: Parameters<typeof Spotlight>) {
  const [panel, send, ...chrome] = args;
  const t = panel.spotlight;
  const expected =
    t?.board || (t?.timeline ? "lanes" : t?.matchday ? "grid" : "rail");
  redraw();
  const active = plugin;
  if (active && t && active.geometry === expected) {
    // The frame stamp does not change with the package, so native would still
    // take a command the old one kept. The host view below keeps plain `send`.
    const owner = registration;
    let offered = true;
    const command = liveSender(send, () => offered && owner === registration);
    try {
      if (
        active.api === 2 &&
        panel.rail.visible &&
        (panel.rail.expanded || panel.tabsFocused)
      )
        return Spotlight(...args);
      const view =
        active.api === 1
          ? active.render(panel, command, ...chrome)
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
                        command(game.live ? game.action : game.detailsAction),
                      details: () => command(game.detailsAction),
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
                back: () => command(panel.back),
              }),
            );
      if (view) {
        if (owner === registration) hooks?.drawn();
        return (
          <View testID="sports-plugin" style={{ flex: 1 }}>
            {view}
          </View>
        );
      }
      offered = false;
    } catch {
      offered = false;
      // The draw may have replaced its own package. Leave the successor alone.
      if (owner === registration) {
        plugin = undefined;
        if (hooks) queueMicrotask(hooks.failed);
      }
    }
  }
  return (
    <View testID="sports-built-in" style={{ flex: 1 }}>
      {Spotlight(...args)}
    </View>
  );
}
