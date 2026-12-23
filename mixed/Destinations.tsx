import {
  cleanup,
  nativeModule,
  openUrl,
  signal,
  Storage,
  Text,
  View,
} from "nsh";
import { Overlay, windowSize } from "nsh";
import type { GuideHeaderFrame, RailFrame } from "./native";
import { destinations, palette } from "./ScreenSlot";
import type { Destination, DestinationFrame } from "./DestinationSDK";

const { GuideHeaderPilot } =
  nativeModule<typeof import("./native")>("patina/desktop");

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
  let changed = false;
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
    Storage.getItem(key)
      .then((raw) => {
        if (!alive || changed || !raw) return;
        const ids = JSON.parse(raw);
        if (Array.isArray(ids))
          starred.set(ids.filter((id) => typeof id === "string").slice(0, 100));
      })
      .catch(temporary);
  }
  function favorite(id: string) {
    if (!alive) return;
    changed = true;
    const next = starred().includes(id)
      ? starred().filter((x) => x !== id)
      : [...starred(), id].slice(-100);
    starred.set(next);
    if (d.source !== "lineup")
      Storage.setItem(key, JSON.stringify(next)).catch(temporary);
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
    <Overlay
      anchor={{ x: 0, y: 0 }}
      placement="bottom"
      align="start"
      onCancel={close}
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

export function destinationRows(
  rail: RailFrame,
  guide: () => GuideHeaderFrame,
) {
  const entries = destinations();
  if (!entries.length) return null;
  const selected = signal<Destination | null>(null);
  return (
    <View>
      {entries.map((d) => (
        <View
          accessible
          role="button"
          accessibilityLabel={d.title}
          testID={"destination-" + d.id}
          onPress={() => selected.set(d)}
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
      {() => {
        const d = selected();
        return d ? page(d, guide, () => selected.set(null)) : null;
      }}
    </View>
  );
}
