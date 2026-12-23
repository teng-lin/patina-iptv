import {
  cleanup,
  nativeModule,
  openUrl,
  signal,
  Storage,
  Text,
  View,
} from "nsh";
import { computed, effect, Overlay, windowSize } from "nsh";
import type { GuideHeaderFrame, RailCommand, RailFrame } from "./native";
import { destinations, palette } from "./ScreenSlot";
import type { Destination, DestinationFrame } from "./DestinationSDK";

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

// Trusted desktop modules only. Commands are bound to the current dialog.
function page(
  d: Destination,
  guide: () => GuideHeaderFrame,
  dismiss: () => void,
) {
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
  function close() {
    if (alive) {
      alive = false;
      dismiss();
    }
  }
  const temporary = () => {
    if (alive) message.set("Favorites are available for this session only");
  };
  if (d.source !== "lineup") {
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
    if (!alive) return;
    const on = !starred().includes(id);
    chosen.set(id, on);
    starred.set(
      on
        ? [...starred(), id].slice(-100)
        : starred().filter((x) => x !== id),
    );
    if (d.source !== "lineup") save(key, id, on).catch(temporary);
  }
  function content() {
    const marks = starred();
    const visible = filter();
    try {
      let items: DestinationFrame["items"];
      if (d.source === "lineup") {
        const f = guide();
        const command = (action: number) =>
          !action
            ? undefined
            : () => {
                if (!alive) return;
                // The host refuses a retired command. Stay open for a new press.
                const now = guide();
                if (now.mount !== f.mount || now.version !== f.version) return;
                close();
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
                  if (!alive) return;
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
      return d.render(
        Object.freeze({
          title: d.title,
          theme: palette,
          items: Object.freeze(items),
          favoritesOnly: visible,
          filter: () => {
            if (alive) filter.set(!visible);
          },
        }),
      );
    } catch {
      return <Text style={{ color: palette.text }}>View unavailable</Text>;
    }
  }
  return (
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
      <View
        style={{ flex: 1, minHeight: 0, backgroundColor: palette.background }}
      >
        <View
          style={{
            flexDirection: "row",
            alignItems: "center",
            gap: 12,
            paddingHorizontal: 16,
            paddingVertical: 10,
          }}
        >
          <View
            testID="destination-close"
            accessible
            role="button"
            accessibilityLabel="Back"
            onPress={close}
            style={{ padding: 12 }}
          >
            <Text style={{ color: palette.text, fontSize: 20 }}>‹ Back</Text>
          </View>
          <Text
            style={{
              color: palette.text,
              fontSize: 22,
              fontWeight: "700",
              flex: 1,
              numberOfLines: 1,
            }}
          >
            {d.title}
          </Text>
          <Text style={{ color: palette.muted, fontSize: 14, flexShrink: 1 }}>
            {message()}
          </Text>
        </View>
        {content}
      </View>
    </Overlay>
  );
}

// One press that asked for a page. The host accepts its ticket for this rail
// mount and version only.
type Request = {
  d: Destination;
  command: RailCommand;
  accepted: boolean;
};

// Shared by every window and never reused, so a late close cannot reach a
// newer page.
let tickets = 0;

// The open destination of one rail. Create it outside the function that draws
// rail frames: a new color or size must not close the dialog. A new version
// must, because a native prompt may now cover the guide.
//
// The host keeps guide keys from a page it knows about. So the page shows only
// while the rail frame carries its ticket, and the host hears of every close.
export function openDestination(
  rail: () => RailFrame,
  selection: () => string,
  guide: () => GuideHeaderFrame,
) {
  const requested = signal<Request | null>(null);
  // The request the host may still hold. Cleanup must not read signals.
  let live: Request | null = null;
  let alive = true;

  function release(request: Request) {
    if (live !== request) return;
    live = null;
    RailPilot.closeDestination(request.command);
  }
  function retire(request: Request) {
    release(request);
    if (alive && requested() === request) requested.set(null);
  }
  function eligible({ d, command }: Request) {
    selection(); // Installed modules changed.
    const { expanded, mount, version } = rail();
    return (
      expanded &&
      mount === command.mount &&
      version === command.version &&
      destinations().includes(d)
    );
  }

  const current = computed(() => {
    const request = requested();
    return request &&
      eligible(request) &&
      rail().destination === request.command.action
      ? request
      : null;
  });
  // Once closed, by either side, stay closed when the rail or ticket returns.
  effect(() => {
    const request = requested();
    if (!request) return;
    if (current() === request) request.accepted = true;
    else if (request.accepted || !eligible(request)) retire(request);
  });
  cleanup(() => {
    alive = false;
    if (live) release(live);
  });
  return {
    open: (id: string, { surface, mount, version }: RailFrame) => {
      if (!alive) return;
      const d = destinations().find((d) => d.id === id);
      if (!d) return;
      if (live) retire(live);
      const command = { surface, mount, version, action: ++tickets };
      if (!alive) return;
      const request = { d, command, accepted: false };
      live = request;
      RailPilot.openDestination(command);
      if (live === request) requested.set(request);
    },
    dialog: () => {
      if (!alive) return null;
      const request = current();
      return request
        ? page(request.d, guide, () => retire(request))
        : null;
    },
  };
}

export function destinationRows(
  rail: RailFrame,
  open: (id: string, rail: RailFrame) => void,
) {
  const entries = destinations();
  if (!entries.length) return null;
  return (
    <View>
      {entries.map((d) => (
        <View
          accessible
          role="button"
          accessibilityLabel={d.title}
          testID={"destination-" + d.id}
          onPress={() => open(d.id, rail)}
          style={{
            height: rail.rows[0]?.height || 44,
            justifyContent: "center",
            paddingHorizontal: rail.padding + rail.margin,
          }}
        >
          <Text
            style={{
              color: palette.text,
              fontSize: rail.textSize,
              numberOfLines: 1,
            }}
          >
            ♫ {d.title}
          </Text>
        </View>
      ))}
    </View>
  );
}
