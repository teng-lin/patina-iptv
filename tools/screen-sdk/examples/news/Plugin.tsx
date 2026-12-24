import { computed, Scroll, Text, View, windowSize, type JSX } from "nsh";
import {
  Button,
  ChannelTile,
  TimelineRow,
  TimelineRuler,
  createGuide,
  createGuideInput,
  createTheme,
  revealRow,
  type Guide,
} from "patina-sdk";

export const api = 5;
export const guideLayout = "backdrop";

type Station = Guide["rows"][number];
const line = { numberOfLines: 1, textOverflow: "ellipsis" } as const;
const nameOf = (channel: string) => (channel.trim() ? channel : "Unnamed station");
const scheduled = (row?: Station) => row?.state === "title" && !!row.title;

function status(row?: Station) {
  if (row?.playing) return row.select ? "PLAYING" : "PLAYING · UNAVAILABLE";
  if (!row?.select) return "UNAVAILABLE";
  if (scheduled(row)) return row.live ? "LIVE" : "SCHEDULED";
  return row.state === "loading" ? "LOADING" : "NO LISTING";
}

// A composing experience may add its own header control. All mutable state,
// including the palette subscription, belongs to one mounted guide.
export function createNewsGuide(accessory?: () => JSX.Element | null) {
  function mountedGuide(read: () => Guide) {
    const theme = createTheme(() => read().theme);
    const guide = createGuide(read);
    const input = createGuideInput(read);
    const inset = computed(() => (read().columnsOpen ? Math.max(0, read().columnsWidth) : 0));
    const width = computed(() => windowSize().width - inset());
    const compact = computed(() => width() < 900 || windowSize().height < 600);
    const narrow = computed(() => width() < 500);
    const padding = () => (compact() ? theme().gap : theme().inset);
    const stationWidth = () =>
      narrow() ? Math.min(140, width() * 0.38) : compact() ? 188 : Math.min(350, width() * 0.27);
    const focus = () => read().rows[guide.focusIndex()];
    const close = () => {
      const frame = read();
      return !frame.covered && frame.columnsOpen ? frame.closeColumns : undefined;
    };
    const refresh = () => {
      const frame = read();
      return !frame.covered && !frame.rows.length ? frame.emptyAction.run : undefined;
    };

    const anchors = Array.from({ length: 9 }, (_, index) => {
      const slot = guide.row(index);
      return revealRow(() => !guide.covered() && slot.focused());
    });
    const rows = anchors.map((anchor, index) => {
      const slot = guide.row(index);
      const item = () => read().rows[index];
      const channel = () => nameOf(slot.channel());
      const label = () => [channel(), status(item()), slot.title()].filter(Boolean).join(" · ");
      const hasMenu = computed(() => !!slot.menu());
      const initials = computed(() => Array.from(channel().trim()).slice(0, 2).join("").toUpperCase());

      return () =>
        slot.visible() ? (
          <View
            testID={"trial-row-" + index}
            ref={anchor.ref}
            onLayout={anchor.onLayout}
            style={{
              height: theme().target + (compact() ? 12 : 24),
              flexShrink: 0,
              flexDirection: "row",
              gap: theme().gap,
              marginBottom: theme().gap / 2,
            }}
          >
            <ChannelTile
              theme={theme}
              command={slot.select}
              focused={slot.keyFocused}
              playing={slot.playing}
              testID={"trial-select-" + index}
              label={label}
            >
              <View style={{ flex: 1, flexDirection: "row", gap: theme().gap }}>
                <View
                  style={{
                    width: stationWidth() - theme().bodySize - theme().gap,
                    paddingLeft: theme().gap,
                    flexDirection: "row",
                    alignItems: "center",
                    gap: theme().gap,
                  }}
                >
                  {() =>
                    narrow() ? null : (
                      <View
                        testID={"station-logo-" + index}
                        style={{
                          width: compact() ? theme().target : theme().target * 1.5,
                          height: theme().target - theme().gap,
                          overflow: "hidden",
                          borderRadius: theme().radius,
                          backgroundColor: theme().background,
                          alignItems: "center",
                          justifyContent: "center",
                        }}
                      >
                        <Text style={{ ...line, fontSize: theme().bodySize, color: theme().muted }}>
                          {initials}
                        </Text>
                        {item()?.logo?.()}
                      </View>
                    )
                  }
                  <View style={{ flex: 1, minWidth: 0, gap: theme().gap / 4 }}>
                    <Text
                      style={{
                        ...line,
                        fontWeight: "800",
                        color: theme().text,
                        fontSize: theme().bodySize,
                      }}
                    >
                      {channel}
                    </Text>
                    <Text style={{ ...line, fontSize: theme().bodySize - 2, color: theme().muted }}>
                      {() => status(item())}
                    </Text>
                  </View>
                </View>
                <TimelineRow
                  theme={theme}
                  time={guide.time}
                  compact={compact}
                  row={item}
                  testID={"airtime-" + index}
                />
              </View>
            </ChannelTile>
            <View style={{ width: theme().target }}>
              {() =>
                hasMenu() ? (
                  <Button
                    theme={theme}
                    command={slot.menu}
                    label={() => channel() + " options"}
                    testID={"trial-options-" + index}
                  >
                    <View style={{ flex: 1, alignItems: "center", justifyContent: "center" }}>
                      <Text style={{ fontSize: theme().bodySize, color: theme().text }}>•••</Text>
                    </View>
                  </Button>
                ) : null
              }
            </View>
          </View>
        ) : null;
    });

    return (
      <View testID="trial-guide" style={{ flex: 1, minHeight: 0 }}>
        {() =>
          guide.covered() ? null : (
            <View
              testID="press-page"
              style={{
                flex: 1,
                minHeight: 0,
                marginLeft: inset(),
                backgroundColor: theme().background,
                padding: padding(),
                gap: theme().gap,
              }}
            >
              <View
                style={{
                  flexDirection: "row",
                  height: theme().target,
                  alignItems: "center",
                  gap: theme().gap,
                }}
              >
                <View
                  testID="press-mark"
                  style={{ width: 6, height: theme().titleSize, backgroundColor: theme().accent }}
                />
                <Text
                  role="header"
                  style={{
                    ...line,
                    flex: 1,
                    fontSize: theme().titleSize,
                    fontWeight: "900",
                    color: theme().text,
                  }}
                >
                  Pressroom
                </Text>
                {accessory}
                {() =>
                  close() ? (
                    <View style={{ height: theme().target, width: theme().target * 1.6 }}>
                      <Button
                        theme={theme}
                        testID="press-close"
                        command={close}
                        label={() => "Close"}
                      />
                    </View>
                  ) : null
                }
              </View>
              {() =>
                guide.count() ? (
                  <View testID="trial-focus" style={{ gap: theme().gap / 2 }}>
                    <View style={{ flexDirection: "row", alignItems: "center", gap: theme().gap }}>
                      <Text style={{ ...line, color: theme().muted, fontSize: theme().bodySize }}>
                        {guide.time}
                      </Text>
                      <Text
                        style={{
                          ...line,
                          flex: 1,
                          fontWeight: "700",
                          fontSize: theme().bodySize,
                          color: theme().text,
                        }}
                      >
                        {() => nameOf(focus()?.channel ?? read().channel)}
                      </Text>
                    </View>
                    <Text
                      style={{
                        ...line,
                        color: theme().text,
                        fontWeight: "800",
                        fontSize: theme().titleSize,
                      }}
                    >
                      {() => (focus() ? focus()?.title || "Schedule unavailable" : read().title)}
                    </Text>
                    {() =>
                      compact() ? null : (
                        <Text style={{ ...line, color: theme().muted, fontSize: theme().bodySize }}>
                          {() => (scheduled(focus()) ? read().description : read().source)}
                        </Text>
                      )
                    }
                  </View>
                ) : null
              }
              {() =>
                guide.count() ? (
                  <View style={{ flexDirection: "row", alignItems: "center", gap: theme().gap }}>
                    <Text
                      style={{
                        width: stationWidth(),
                        fontSize: theme().bodySize - 2,
                        color: theme().muted,
                      }}
                    >
                      STATION
                    </Text>
                    <TimelineRuler
                      theme={theme}
                      time={guide.time}
                      compact={compact}
                      testID="press-ruler"
                    />
                    <View style={{ width: theme().target }} />
                  </View>
                ) : null
              }
              <Scroll
                scrollable={input.scrollable()}
                style={{ flex: 1, minHeight: 0 }}
                onLayout={() => anchors[guide.focusIndex()]?.onLayout()}
              >
                <View onWheel={input.wheel()} style={{ flexShrink: 0 }}>
                  {rows}
                </View>
                {() =>
                  guide.count() ? null : (
                    <View style={{ gap: theme().gap, padding: padding() }}>
                      <Text style={{ fontSize: theme().bodySize, color: theme().text }}>
                        {() => read().emptyMessage || "No stations available"}
                      </Text>
                      {() =>
                        refresh() ? (
                          <View style={{ height: theme().target }}>
                            <Button
                              theme={theme}
                              testID="press-empty"
                              command={refresh}
                              label={() => read().emptyAction.label || "Refresh"}
                            />
                          </View>
                        ) : null
                      }
                    </View>
                  )
                }
              </Scroll>
            </View>
          )
        }
      </View>
    );
  }

  return { mountedGuide, views: { guide: (snapshot: Guide) => mountedGuide(() => snapshot) } };
}

const news = createNewsGuide();
export const mountedGuide = news.mountedGuide;
export const views = { guide: news.views.guide };
