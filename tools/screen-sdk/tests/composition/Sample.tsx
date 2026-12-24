// Two modules in one shell. One brings a card and two pages, the other only
// themes, so every part must draw in a theme that its own module never saw.
import { computed, signal, Text, View } from "nsh";
import {
  Button, Card, createExperiences, createNavigation, createTheme, defineExperience,
  type Command, type ExperienceContext, type NavigationHost, type OfferedDestination,
  type OfferedTheme, type Page, type Theme,
} from "patina-sdk";

export type Palette = Pick<Theme, "background" | "text" | "muted" | "accent">;
export type Services = {
  /** The theme in use. A part reads it in bindings and never imports another. */
  theme: () => Theme;
  now: () => string;
  /** The command that opens a page from Home. Undefined while it may not open. */
  show: (id: string) => Command | undefined;
};
export type Host = {
  navigation: NavigationHost<OfferedDestination>;
  palette: () => Palette;
  /** Undefined while the host shares no programme data. */
  now: () => (() => string) | undefined;
};
const { component, destination, experience } = defineExperience<Services>();

/**
 * use() follows the whole registry, so a binding that builds controls from it
 * runs again when any module joins or leaves, and they lose their state.
 * Going through computed, it runs again only when the service itself changes.
 */
function themeOf(use: ExperienceContext<Services, "theme">["use"]) {
  return computed(() => use("theme"));
}

/** A control with state of its own, which a remount would lose. */
function Pin(props: { id: string; theme: () => Theme }) {
  const pinned = signal(false);
  const toggle = () => pinned.set(!pinned());
  return <View style={{ width: 120, height: props.theme().target }}>
    <Button testID={props.id} theme={props.theme} label={() => pinned() ? "Pinned" : "Pin"} command={() => toggle} />
  </View>;
}

function schedulePage(id: string, title: string) {
  return destination({
    id, title, needs: ["theme", "now"],
    render: ({ use }) => {
      const service = themeOf(use);
      return <View testID={"page-" + id}>
        <Text style={{ color: service()?.().text }}>{() => title + " · " + (use("now")?.() ?? "")}</Text>
        {() => { const theme = service(); return theme ? <Pin id={"pin-" + id} theme={theme} /> : null; }}
      </View>;
    },
  });
}

export const schedule = () => experience({
  schema: 1, id: "schedule", title: "Schedule", capabilities: ["theme", "now", "show"],
  destinations: [schedulePage("now", "On now"), schedulePage("later", "Later")],
  components: [component({
    id: "now-card", slot: "home", needs: ["theme", "now"], wants: ["show"],
    render: ({ use }) => {
      const service = themeOf(use);
      return <View>
        {() => {
          const theme = service();
          return theme ? <View>
            <View style={{ width: 280, height: 120 }}>
              <Card testID="now-card" theme={theme} label={() => "On now · " + (use("now")?.() ?? "")}
                command={() => use("show")?.("now")} />
            </View>
            <Pin id="pin-card" theme={theme} />
          </View> : null;
        }}
      </View>;
    },
  })],
});

export const looks = () => experience({
  schema: 1, id: "looks", title: "Looks",
  themes: [
    { id: "dusk", title: "Dusk", options: { mode: "extend", tokens: { background: "#1d1430", text: "#f6efff", muted: "#cbbce6", accent: "#ffb454", radius: 20 } } },
    { id: "paper", title: "Paper", options: { mode: "replace", tokens: {
      background: "#ffffff", surface: "#f4f1ea", hover: "#ebe6da", pressed: "#e2dccd", text: "#1b1b1b", muted: "#4a4a4a",
      accent: "#7a2e00", onAccent: "#ffffff", border: "#6b6b6b", danger: "#9b0000",
      radius: 0, gap: 8, inset: 16, bodySize: 16, titleSize: 24, target: 48, motionMs: 0,
    } } },
  ],
});

/** Create once per window, outside anything that redraws. */
export function createSampleShell(host: Host) {
  const chosen = signal<OfferedTheme | undefined>(undefined);
  const nav = createNavigation<OfferedDestination>({
    scope: () => host.navigation.scope(),
    ticket: () => host.navigation.ticket(),
    open: () => host.navigation.open(),
    close: ticket => host.navigation.close(ticket),
    // The registry says whether the page still exists, the host whether it may show.
    allowed: route => route.live() && host.navigation.allowed(route),
  });
  // Only Home may start a history. A page moves on with its own page.push.
  const show = (id: string) => {
    const route = shell.destination(id);
    return route && !nav.pages().length && host.navigation.allowed(route) ? route.open : undefined;
  };
  const shell = createExperiences<Services>({
    capabilities: ["theme", "now", "show"], reserved: ["home"],
    grants: () => host.navigation.scope() === undefined ? {} : { theme: readTheme, now: host.now(), show },
    open: route => { nav.open(route); },
  });
  // Compare the object, not the ID. A theme that left or was replaced is not
  // the one the viewer chose, so the host palette returns.
  const current = () => shell.themes().find(entry => entry === chosen());
  const theme = createTheme(() => host.palette(), () => current()?.options ?? {});
  function readTheme() { return theme(); }

  const slot = (id: string, label: string, command: () => Command | undefined, selected?: () => boolean) =>
    <View style={{ width: 120, height: theme().target }}>
      <Button testID={id} theme={theme} label={() => label} command={command} selected={selected} />
    </View>;

  function PageView(props: { page: Page<OfferedDestination> }) {
    const page = props.page;
    const back = () => page.back();
    const others = () => shell.destinations().filter(entry => entry !== page.route);
    return <View>
      {slot("back-" + page.route.id, "Back", () => page.live() ? back : undefined)}
      <Each of={others()} key={entry => entry}>{entry => {
        const route = entry();
        const go = () => { page.push(route); };
        return slot(page.route.id + "-to-" + route.id, route.title,
          () => page.live() && host.navigation.allowed(route) ? go : undefined);
      }}</Each>
      {page.route.render()}
    </View>;
  }

  function render() {
    const inherit = () => chosen.set(undefined);
    const layer = (hidden: () => boolean, children: () => ReturnType<typeof View>) =>
      <View accessibilityElementsHidden={hidden()}
        style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0, visibility: hidden() ? "hidden" : "visible" }}>
        {children()}
      </View>;
    return <View testID="shell" style={{ flex: 1, backgroundColor: theme().background }}>
      <View style={{ flexDirection: "row" }}>
        {slot("theme-host", "Host", () => inherit, () => !current())}
        <Each of={shell.themes()} key={entry => entry}>{entry => {
          const offered = entry();
          const choose = () => chosen.set(offered);
          return slot("theme-" + offered.id, offered.title, () => choose, () => current() === offered);
        }}</Each>
      </View>
      <View style={{ flex: 1 }}>
        {layer(() => nav.pages().length > 0, () =>
          <Each of={shell.components("home")} key={entry => entry}>{entry => <>{entry().render()}</>}</Each>)}
        <Each of={nav.pages()} key={page => page}>{(page, index) =>
          layer(() => index() !== nav.pages().length - 1, () => <PageView page={page()} />)}</Each>
      </View>
    </View>;
  }
  return { shell, nav, show, render };
}
