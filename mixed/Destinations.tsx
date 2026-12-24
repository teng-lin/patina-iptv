import {
  cleanup,
  ErrorBoundary,
  Image,
  nativeModule,
  openUrl,
  signal,
  Storage,
  Text,
  View,
} from "nsh";
import { computed, effect, Overlay, untracked, windowSize } from "nsh";
import type { GuideHeaderFrame, RailCommand, RailFrame } from "./native";
import { destinationResult, destinations, guideRail, guideTheme, palette } from "./ScreenSlot";
import { keepFocus, newsEntry, newsFrame, newsOpen } from "./NewsRoute";
import { Pressroom } from "./Pressroom";
import type { Destination, DestinationFrame } from "./DestinationSDK";
import { createServices, type ServiceGrant } from "./CatalogServices";
import type { CatalogSources } from "./GuideServices";
import { createNavigation, type Page } from "./navigation";
import { BACK_ICON } from "./DefaultTheme";

const { GuideHeaderPilot, RailPilot } =
  nativeModule<typeof import("./native")>("patina/desktop");

function savedIds(raw: string | null): string[] {
  const ids = JSON.parse(raw || "[]");
  return Array.isArray(ids)
    ? ids.filter((id) => typeof id === "string").slice(0, 100)
    : [];
}

// Several windows can show one destination. Apply each change to what is
// stored now, one at a time, so none is lost.
let saving: Promise<unknown> = Promise.resolve();
function save(key: string, id: string, on: boolean) {
  const saved = saving.then(async () => {
    const raw = await Storage.getItem(key);
    let ids: string[] = [];
    try {
      ids = savedIds(raw);
    } catch {
      // Replace an unreadable list.
    }
    ids = ids.filter((x) => x !== id);
    if (on) ids.push(id);
    await Storage.setItem(key, JSON.stringify(ids.slice(-100)));
  });
  saving = saved.catch(() => {});
  return saved;
}

// A package may bring its guide's colors. Unusable ones leave the host's.
function pageTheme(theme: Destination["theme"]): DestinationFrame["theme"] {
  if (!theme || typeof theme !== "object") return palette;
  const { accent, text, muted, background } = theme;
  const usable = [accent, text, muted, background].every(
    (color) => typeof color === "string" && /^#(?:[\da-f]{3}|[\da-f]{6})$/i.test(color),
  );
  return usable ? Object.freeze({ accent, text, muted, background }) : palette;
}

// Trusted desktop modules only. Commands are bound to the current dialog.
function page(
  shown: Page<Destination>,
  guide: () => GuideHeaderFrame,
  closeAll: () => void,
  find: (id: string) => Destination | undefined,
  sources?: CatalogSources,
) {
  const d = shown.route;
  // The host's own page, which no package can register.
  const news = untracked(() => newsEntry(guide().surface)) === d;
  const focus = news ? keepFocus(shown.live, shown.focusable) : undefined;
  const theme = pageTheme(news ? untracked(guideTheme) : d.theme);
  const starred = signal<string[]>([]);
  const filter = signal(false);
  const message = signal("");
  const key = "layout.favorites." + d.id;
  let alive = true;
  // Choices made here, which win over the list still being read.
  const chosen = new Map<string, boolean>();
  cleanup(() => {
    alive = false;
  });
  // A page below another one is still alive, but its commands are not.
  const active = () => alive && untracked(shown.live);
  const temporary = () => {
    if (alive) message.set("Favorites are available for this session only");
  };
  const catalog = d.source === "channels" && sources ? sources : undefined;
  const mount = computed(() => {
    if (!catalog || !shown.live()) return;
    const f = catalog.channels();
    return f.visible && f.mount && f.surface === guide().surface ? f.mount : undefined;
  });
  const grant = computed<ServiceGrant | undefined>(() => {
    if (!mount()) return;
    const scope: ServiceGrant = Object.freeze({
      current: (): boolean => active() && untracked(grant) === scope,
      channels: true, tune: d.tune === true, media: false, preview: false, record: false, resume: false,
    });
    return scope;
  });
  const service = computed(() => catalog && grant()
    ? createServices(grant, catalog.channels, catalog.media) : undefined);
  if (news) {
    effect(() => newsOpen(shown.live()));
    cleanup(() => newsOpen(false));
  } else if (!d.source) {
    // A page that just closed may still be saving the same list.
    saving
      .then(() => Storage.getItem(key))
      .then((raw) => {
        if (!alive) return;
        const ids = savedIds(raw).filter((id) => !chosen.has(id));
        for (const [id, on] of chosen) if (on) ids.push(id);
        starred.set(ids.slice(-100));
      })
      .catch(temporary);
  }
  function favorite(id: string) {
    if (!active()) return;
    const on = !starred().includes(id);
    chosen.set(id, on);
    starred.set(
      on
        ? [...starred(), id].slice(-100)
        : starred().filter((x) => x !== id),
    );
    if (d.source !== "lineup") save(key, id, on).catch(temporary);
  }
  function project(): DestinationFrame {
    const marks = starred();
    const visible = filter();
    let items: DestinationFrame["items"];
    if (d.source === "channels") {
      items = [];
    } else if (d.source === "lineup") {
      const f = guide();
      const command = (action: number) =>
        !action
          ? undefined
          : () => {
              if (!active()) return;
              // The host refuses a retired command. Stay open for a new press.
              const now = guide();
              if (now.mount !== f.mount || now.version !== f.version) return;
              closeAll();
              GuideHeaderPilot.send({
                surface: f.surface,
                mount: f.mount,
                version: f.version,
                action,
              });
            };
      items =
        f.full?.active && !f.full.covered
          ? f.lineup.map((row) =>
              Object.freeze({
                title: row.channel,
                subtitle: row.title || row.timeSpan,
                verb: row.live ? "Play" : "Details",
                favorite: marks.includes(row.channel),
                toggle: () => favorite(row.channel),
                activate: command(row.select),
                options: command(row.menu),
              }),
            )
          : [];
    } else {
      items = d.items.map((item) => {
        const url = item.url;
        const valid =
          typeof url === "string" &&
          url.length < 2048 &&
          /^https:\/\/[A-Za-z0-9.-]+\/[^\s\\]*$/.test(url);
        return Object.freeze({
          title: item.title,
          subtitle: item.subtitle,
          verb: /[\u4e00-\u9fff]/.test(d.title)
            ? "在" + d.title + "中打开"
            : "Open in " + d.title,
          favorite: marks.includes(item.id),
          toggle: () => favorite(item.id),
          activate: valid
            ? () => {
                if (!active()) return;
                message.set("Opening…");
                openUrl(url)
                  .then((result) => {
                    if (alive)
                      message.set(
                        result.opened
                          ? "Opened externally"
                          : "Could not open link",
                      );
                  })
                  .catch(() => {
                    if (alive) message.set("Could not open link");
                  });
              }
            : undefined,
        });
      });
    }
    return Object.freeze({
      title: d.title,
      channels: service()?.channels(),
      theme,
      items: Object.freeze(items),
      favoritesOnly: visible,
      filter: () => {
        if (active()) filter.set(!visible);
      },
      open: (id) => {
        const next = find(id);
        return !!next && shown.push(next);
      },
      focusable: shown.focusable,
    });
  }
  function unavailable() {
    destinationResult(d, false);
    return <Text style={{ color: theme.text }}>View unavailable</Text>;
  }
  function content() {
    if (focus) {
      const read = newsFrame(guide, shown.live, {
        theme: () => theme,
        focusable: focus.focusable,
        send: (command) => GuideHeaderPilot.send(command),
        close: closeAll,
      });
      return (
        <ErrorBoundary fallback={unavailable}>
          {() => untracked(() => Pressroom(read))}
        </ErrorBoundary>
      );
    }
    const { mounted } = d;
    if (typeof mounted === "function") {
      const frame = computed(project);
      // Bindings can fail long after the first draw, so guard the whole visit.
      return (
        <ErrorBoundary fallback={unavailable}>
          {() => {
            const view = untracked(() => mounted(frame));
            if (!view) return unavailable();
            destinationResult(d, true);
            return view;
          }}
        </ErrorBoundary>
      );
    }
    try {
      const result = d.render(project());
      destinationResult(d, !!result);
      return result;
    } catch {
      return unavailable();
    }
  }
  return (
      <View
        style={{ flex: 1, minHeight: 0, backgroundColor: theme.background }}
      >
        <View
          style={{
            flexDirection: "row",
            alignItems: "center",
            gap: 12,
            // The overlay sits 8 points inside the window: Back lands at
            // 20 by 16, as on the other pages.
            paddingHorizontal: 12,
            paddingVertical: 8,
          }}
        >
          <View
            testID="destination-close"
            accessible
            role="button"
            accessibilityLabel="Back"
            onFocus={focus?.release}
            onPress={shown.back}
            style={{
              width: 48,
              height: 48,
              flexShrink: 0,
              alignItems: "center",
              justifyContent: "center",
            }}
          >
            <View
              testID="destination-close-fill"
              style={{
                position: "absolute",
                left: 0,
                top: 0,
                width: 48,
                height: 48,
                borderRadius: 24,
                backgroundColor: theme.text,
                opacity: 0.086,
              }}
            />
            <Image src={BACK_ICON} style={{ width: 26, height: 26, tintColor: theme.text }} />
          </View>
          <Text
            style={{
              color: theme.text,
              fontSize: 22,
              fontWeight: "700",
              flex: 1,
              numberOfLines: 1,
            }}
          >
            {d.title}
          </Text>
          <Text style={{ color: theme.muted, fontSize: 14, flexShrink: 1 }}>
            {message()}
          </Text>
        </View>
        {content}
      </View>
  );
}

// Shared by every window and never reused, so a late close cannot reach a
// newer page.
let tickets = 0;

// How a guide that draws the rail itself opens a page of that window's rail.
const openers = new Map<number, (id: string, rail: RailFrame) => void>();
export function openPage(id: string, rail: RailFrame) {
  openers.get(rail.surface)?.(id, rail);
}

// The open pages of one rail. Create it outside the function that draws rail
// frames: a new color or size must not close them. A new version must, because
// a native prompt may now cover the guide.
//
// The host keeps guide keys from a page it knows about. So pages show only
// while the rail frame carries their ticket, and the host hears of every close.
// Native Back drops the ticket. The page below then asks for its own.
export function openDestination(
  rail: () => RailFrame,
  selection: () => string,
  guide: () => GuideHeaderFrame,
  sources?: CatalogSources,
) {
  let held: RailCommand | undefined;
  const nav = createNavigation<Destination>({
    scope: () => {
      const { expanded, canNavigate, surface, mount, version } = rail();
      // A guide that draws the rail itself never opens the native one.
      return (guideRail() ? canNavigate : expanded) ? [surface, mount, version].join("/") : undefined;
    },
    // Reinstalled modules are new objects, so their old pages close.
    allowed: (d) => {
      selection(); // A view that failed is announced only here.
      return destinations().includes(d) || newsEntry(rail().surface) === d;
    },
    ticket: () => rail().destination,
    open: () => {
      const { surface, mount, version } = rail();
      held = { surface, mount, version, action: ++tickets };
      RailPilot.openDestination(held);
      return tickets;
    },
    close: (ticket) => {
      if (held?.action === ticket) RailPilot.closeDestination(held);
    },
  });
  // Pages of a package open only that package's pages.
  const find = (id: string) =>
    untracked(destinations).find((d) => d.id === id);
  const showing = computed(() => nav.pages().length > 0);
  const open = (id: string, { mount, version }: RailFrame) => {
    const now = untracked(rail);
    const d = find(id) ?? untracked(() => {
      const news = newsEntry(now.surface);
      return news?.id === id ? news : undefined;
    });
    if (d && now.mount === mount && now.version === version) nav.open(d);
  };
  effect(() => {
    const { surface, mount } = rail();
    if (!mount) return;
    openers.set(surface, open);
    cleanup(() => { if (openers.get(surface) === open) openers.delete(surface); });
  });
  return {
    open,
    dialog: () =>
      showing() ? (
        // Let the window Back handler reject a release that belongs to a replaced page.
        <Overlay
          anchor={{ x: 0, y: 0 }}
          placement="bottom"
          align="start"
          style={{
            width: windowSize().width,
            height: windowSize().height,
            backgroundColor: palette.background,
          }}
        >
          <Each of={nav.pages()} key={(p) => p}>
            {(p, index) => {
              const covered = () => index() !== nav.pages().length - 1;
              return (
                <View
                  accessibilityElementsHidden={covered()}
                  style={{
                    position: "absolute",
                    top: 0,
                    left: 0,
                    right: 0,
                    bottom: 0,
                    visibility: covered() ? "hidden" : "visible",
                  }}
                >
                  {page(p(), guide, nav.closeAll, find, sources)}
                </View>
              );
            }}
          </Each>
        </Overlay>
      ) : null,
  };
}

const PAGE_ICON = "data:image/svg+xml," + encodeURIComponent(
  '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="M4 4h16v16H4ZM7 8h10M7 12h10M7 16h6" stroke="white" fill="none" stroke-width="1.8"/></svg>');

function entriesFor(surface: number) {
  return destinations().filter(d => d.source !== "channels" || surface === 0)
    .concat(newsEntry(surface) ?? []);
}

/** The page rows of the panel, for a guide that draws the rail itself. */
export function destinationItems(surface: number) {
  return entriesFor(surface).map((d) => ({
    id: d.id,
    label: d.source === "channels" && d.id === "news" && d.title === "News" ? "Pressroom" : d.title,
    icon: PAGE_ICON,
  }));
}

export function destinationRows(
  rail: RailFrame,
  open: (id: string, rail: RailFrame) => void,
) {
  const news = newsEntry(rail.surface);
  const entries = entriesFor(rail.surface);
  if (!entries.length) return null;
  // Published Pressroom presets use the original News title and route.
  const pressroom = (d: typeof entries[number]) =>
    d.source === "channels" && d.id === "news" && d.title === "News";
  const newspaper = (d: typeof entries[number]) => d === news || pressroom(d);
  return (
    <View>
      {entries.map((d) => (
        <View
          accessible
          role="button"
          accessibilityLabel={pressroom(d) ? "Pressroom" : d.title}
          testID={"destination-" + d.id}
          onPress={() => open(d.id, rail)}
          style={{
            height: rail.rows[0]?.height || 44,
            flexDirection: "row",
            alignItems: "center",
            gap: rail.gap,
            paddingHorizontal: rail.padding + (rail.rows[0]?.sideMargin ?? rail.margin),
          }}
        >
          {newspaper(d) ? (
            <View style={{width:rail.iconSize, height:rail.iconSize, justifyContent:"center"}}>
              <View style={{borderWidth:1.5, borderColor:palette.text, borderRadius:2, padding:3, gap:2}}>
                <View style={{height:3, backgroundColor:palette.text}} />
                <View style={{height:1, backgroundColor:palette.text}} />
                <View style={{height:1, width:"65%", backgroundColor:palette.text}} />
              </View>
            </View>
          ) : null}
          <Text
            style={{
              flex: 1,
              color: palette.text,
              fontFamily: rail.fontFamily,
              fontSize: rail.textSize,
              numberOfLines: 1,
            }}
          >
            {pressroom(d) ? "Pressroom" : d === news || d.source === "channels" ? d.title : "♫ " + d.title}
          </Text>
        </View>
      ))}
    </View>
  );
}
