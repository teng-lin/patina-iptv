import { Image, Scroll, Text, View, type ScrollRef } from "nsh";
import type { SportsFrame, SportsItem, SportsSide } from "./native";
import { ensureSportsFont, SpotlightArt, headline, stadium } from "./SpotlightArt";

const white = "#FFFFFF",
  muted = "#FFFFFFC4",
  clear = "#00000000";
const paths = {
  tv: "M3 6h18v14H3ZM8 2l4 4 4-4M8 23l2-3m6 3-2-3",
  prev: "M15 5l-7 7 7 7",
  next: "M9 5l7 7-7 7",
  back: "M20 12H4M11 5l-7 7 7 7",
  search: "M17 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0M15 15l6 6",
  play: "M6 4l14 8-14 8Z",
  list: "M3 6h2m4 0h12M3 12h2m4 0h12M3 18h2m4 0h12",
  eye: "M2 12Q12 -3 22 12Q12 27 2 12ZM15 12a3 3 0 1 1-6 0a3 3 0 1 1 6 0",
  refresh: "M3 10a9 9 0 1 1 2 8M3 4v6h6",
};

export function Spotlight(
  panel: SportsFrame,
  send: (action: number) => void,
  preview: () => ReturnType<typeof View> | null,
  navigation: () => ReturnType<typeof View> | null,
) {
  const t = panel.spotlight;
  if (!t || !panel.visible) return null;
  ensureSportsFont();
  const {
    width: w,
    height: h,
    accent,
    main,
    window: ink,
    panel: base,
    alt,
  } = t;
  // Use a 16:9 canvas for the featured game. The hero meets its
  // lower edge, even when the window is several times taller than the artwork.
  const tall = w < h;
  const portrait = h >= w * 1.42;
  const matchday = t.matchday;
  const scale = matchday
    ? Math.max(
        0.8,
        Math.min(
          Math.max(1, w / 1416),
          Math.max(0.8, h / 790),
          Math.max(0.8, w / 1100),
        ),
      )
    : Math.max(
        0.55,
        tall
          ? Math.min(w / (portrait ? 730 : 930), h / 1020)
          : Math.min(w / 1380, h / 790),
      );
  const u = (x: number) => Math.round(x * scale);
  const pad = matchday ? t.inset : u(tall ? 32 : 54);
  const headerHeight = Math.max(54, u(tall ? 72 : 92));
  const artHeight = (w * 9) / 16;
  const heroTop = Math.max(
    headerHeight,
    Math.round(artHeight * (portrait ? 0.88 : 0.74)),
  );
  const grid = t.columns > 0;
  const font = t.fontFamily;
  const icon = (name: keyof typeof paths, n = 22, color = white) => (
    <Image
      accessible={false}
      src={
        "data:image/svg+xml," +
        encodeURIComponent(
          `<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 24 24"><path d="${paths[name]}" stroke="white" fill="${name === "play" ? "white" : "none"}" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/></svg>`,
        )
      }
      style={{ width: u(n), height: u(n), flexShrink: 0, tintColor: color }}
    />
  );
  const raw = panel.events;
  const at = Math.max(
    0,
    raw.findIndex((e) => e.active),
  );
  const event = raw[at];

  const title = event?.title || panel.title;
  const sides = event?.sides || [];
  const scores = (event?.score || "").split("–");
  const control = (id: string) =>
    panel.controls.find((c) => c.id === "sports-control-" + id);
  const search = control("search");
  const toggle = panel.controls.find((c) => c.isSwitch);
  const now = control("now");
  const refresh = control("refresh");
  const more = panel.controls.filter(
    (c) => c !== refresh && c !== now && c !== search && c !== toggle,
  );
  const chip = (c: SportsItem) => (
    <View
      testID={c.id}
      accessible
      focusable
      role={c.isSwitch ? "switch" : "button"}
      accessibilityLabel={c.title}
      accessibilityState={
        c.isSwitch ? { checked: c.checked } : { selected: c.active }
      }
      onPress={() => send(c.action)}
      class="hover:bg-[#FFFFFF24]"
      style={{
        flexDirection: "row",
        alignItems: "center",
        justifyContent: "center",
        gap: u(9),
        minHeight: Math.max(42, u(44)),
        paddingHorizontal: u(12),
        borderRadius: u(7),
        backgroundColor: c.active ? main : clear,
        flexShrink: 0,
      }}
    >
      {c === refresh
        ? icon("refresh", 19, muted)
        : c === search
          ? icon("search")
          : c.isSwitch
            ? icon("eye", 21, muted)
            : null}
      {c !== search && c !== refresh ? (
        <Text
          style={{
            fontFamily: font,
            fontSize: Math.max(14, u(16)),
            fontWeight: 600,
            color: white,
            numberOfLines: 1,
          }}
        >
          {c.title}
        </Text>
      ) : null}
    </View>
  );
  const crest = (side: SportsSide, n: number) => (
    <View
      style={{
        width: u(n),
        height: u(n),
        flexShrink: 0,
        alignItems: "center",
        justifyContent: "center",
      }}
    >
      {side.badge ? (
        <Image
          src={side.badge}
          accessible={false}
          style={{ width: u(n), height: u(n), objectFit: "contain" }}
        />
      ) : (
        <View
          style={{
            width: u(n * 0.95),
            height: u(n * 0.95),
            backgroundColor: alt,
            borderRadius: u(n * 0.5),
            alignItems: "center",
            justifyContent: "center",
          }}
        >
          <Text
            style={{
              color: accent,
              fontSize: u(n * 0.32),
              fontWeight: 800,
              numberOfLines: 1,
            }}
          >
            {side.initials || side.name.slice(0, 2)}
          </Text>
        </View>
      )}
    </View>
  );
  const cardGap = u(15);
  const columns = grid ? t.columns : tall ? 3 : 5;
  const cardWidth = Math.max(
    174,
    Math.floor((w - 2 * pad - cardGap * (columns - 1)) / columns),
  );
  const cardHeight = Math.max(112, u(grid ? 151 : 150));
  const jump = (offset: number) => {
    const target = raw[at + offset];
    return (
      <View
        accessible
        focusable={!!target}
        role="button"
        accessibilityLabel={offset < 0 ? "Previous game" : "Next game"}
        accessibilityState={{ disabled: !target }}
        class="hover:bg-[#FFFFFF28]"
        onPress={target ? () => send(target.focusAction) : undefined}
        style={{
          opacity: target ? 1 : 0.3,
          alignItems: "center",
          justifyContent: "center",
          width: Math.max(42, u(42)),
          height: Math.max(42, u(42)),
          borderRadius: u(22),
          backgroundColor: "#FFFFFF12",
        }}
      >
        {icon(offset < 0 ? "prev" : "next", 20)}
      </View>
    );
  };
  const card = (e: SportsItem, index: number) => {
    const chosen = index === at;
    const pair = e.score.split("–");
    const details = e.detailsAction ? () => send(e.detailsAction) : undefined;
    return (
      <View
        testID={e.id}
        accessible
        focusable
        role="button"
        accessibilityLabel={[e.title, e.phase, e.score]
          .filter(Boolean)
          .join(", ")}
        accessibilityState={{ selected: chosen }}
        onPress={() =>
          send(
            e.live
              ? e.action
              : matchday && e.detailsAction
                ? e.detailsAction
                : e.focusAction,
          )
        }
        onLongPress={details}
        onContextMenu={details}
        class="hover:bg-[#374753]"
        style={{
          width: cardWidth,
          height: cardHeight,
          flexShrink: 0,
          paddingHorizontal: u(15),
          paddingVertical: u(13),
          borderRadius: u(15),
          borderWidth: chosen && panel.cardsFocused ? Math.max(2, u(3)) : 1,
          borderColor: chosen ? accent : "#FFFFFF1F",
          backgroundColor: chosen ? main : base,
          justifyContent: "space-between",
        }}
      >
        <View style={{ flexDirection: "row", alignItems: "center", gap: u(6) }}>
          <Text
            style={{
              fontFamily: font,
              fontWeight: 600,
              fontSize: Math.max(12, u(14)),
              color: chosen ? white : muted,
              flex: 1,
              numberOfLines: 1,
              textOverflow: "ellipsis",
            }}
          >
            {e.competition}
          </Text>
          <Text
            style={{
              fontFamily: font,
              fontSize: Math.max(12, u(14)),
              color: e.live ? "#FF9085" : chosen ? white : accent,
              numberOfLines: 1,
            }}
          >
            {e.phase.split(" · ")[0]}
          </Text>
        </View>
        {e.sides.length ? (
          e.sides.map((side, j) => (
            <View
              style={{ flexDirection: "row", alignItems: "center", gap: u(9) }}
            >
              {crest(side, 33)}
              <Text
                style={{
                  flex: 1,
                  fontSize: Math.max(14, u(18)),
                  fontFamily: font,
                  fontWeight: 700,
                  color: white,
                  numberOfLines: 1,
                  textOverflow: "ellipsis",
                }}
              >
                {side.name}
              </Text>
              {pair[j] ? (
                <Text
                  style={{ fontSize: u(20), fontWeight: 700, color: white }}
                >
                  {pair[j]}
                </Text>
              ) : null}
            </View>
          ))
        ) : (
          <Text style={{ color: white, fontSize: u(18), numberOfLines: 2 }}>
            {e.title}
          </Text>
        )}
        {!e.score ? (
          <Text
            style={{
              color: muted,
              fontSize: Math.max(12, u(13)),
              numberOfLines: 1,
            }}
          >
            {e.phase
              .split(" · ")
              .slice(1)
              .join(" · ")
              .replace(/ \(UTC.*?\)$/, "")}
          </Text>
        ) : null}
      </View>
    );
  };
  const groups = panel.groups;
  const selected = groups.findIndex((c) => c.active);
  const actionHeight = matchday ? Math.max(42, u(44)) : Math.max(46, u(57));
  const big = Math.max(
    38,
    Math.min(
      tall ? (portrait ? 76 : 64) : 79,
      (tall ? (portrait ? 1050 : 1300) : 1050) /
        Math.max(...sides.map((s) => s.name.length), 1),
    ),
  );
  const detail = event?.detailsAction
    ? () => send(event.detailsAction)
    : undefined;
  const hint = panel.okHint.replace(/^OK: /, "").split(" · ")[0];
  const label = hint ? hint[0].toUpperCase() + hint.slice(1) : "";
  const tabs = () => (
    <Scroll
      horizontal
      scrollbar={false}
      style={{ flex: 1, height: Math.max(46, u(55)) }}
      ref={(node: ScrollRef | null) => {
        if (node)
          node.scrollTo({
            x: Math.max(0, u((selected - 2) * 115)),
            animated: false,
          });
      }}
    >
      <View
        testID="sports-groups"
        style={{ flexDirection: "row", alignItems: "center", gap: u(21) }}
      >
        {groups.map((c) => (
          <View
            testID={c.id}
            accessible
            focusable
            role="tab"
            accessibilityLabel={c.title}
            accessibilityState={{ selected: c.active }}
            onPress={() => send(c.action)}
            onLongPress={
              c.detailsAction ? () => send(c.detailsAction) : undefined
            }
            onContextMenu={
              c.detailsAction ? () => send(c.detailsAction) : undefined
            }
            style={{
              height: Math.max(44, u(51)),
              justifyContent: "center",
              paddingHorizontal: u(4),
              backgroundColor: c.active && panel.tabsFocused ? main : clear,
              borderBottomWidth: Math.max(2, u(3)),
              borderBottomColor: c.active ? accent : clear,
            }}
          >
            <Text
              style={{
                fontFamily: font,
                fontSize: Math.max(15, u(18)),
                fontWeight: 600,
                color: c.active ? white : muted,
                numberOfLines: 1,
              }}
            >
              {c.title}
            </Text>
          </View>
        ))}
      </View>
    </Scroll>
  );
  const controls = () => (
    <View
      testID="sports-controls"
      style={{
        flexDirection: "row",
        alignItems: "center",
        gap: u(12),
        flexWrap: matchday ? "nowrap" : "wrap",
      }}
    >
      {event && label && event.live ? (
        <View
          testID="sports-spotlight-active"
          accessible
          focusable
          role="button"
          accessibilityLabel={label + " · " + title}
          onPress={() => send(event.action)}
          onLongPress={detail}
          onContextMenu={detail}
          class="hover:bg-[#386C8D]"
          style={{
            height: actionHeight,
            backgroundColor: main,
            borderWidth: 1.5,
            borderColor: accent,
            borderRadius: u(9),
            paddingHorizontal: u(matchday ? 14 : 20),
            flexDirection: "row",
            gap: u(9),
            alignItems: "center",
          }}
        >
          {icon("play", 20)}
          <Text
            style={{
              fontFamily: font,
              fontWeight: 700,
              fontSize: Math.max(15, u(19)),
              color: white,
            }}
          >
            {label}
          </Text>
        </View>
      ) : null}
      {detail ? (
        <View
          accessible
          focusable
          role="button"
          accessibilityLabel="Details"
          testID="sports-spotlight-details"
          onPress={detail}
          class="hover:bg-[#FFFFFF33]"
          style={{
            height: actionHeight,
            backgroundColor: label ? alt : main,
            borderRadius: u(9),
            paddingHorizontal: u(matchday ? 14 : 20),
            flexDirection: "row",
            alignItems: "center",
            gap: u(10),
          }}
        >
          {icon("list", 21)}
          <Text
            style={{
              fontFamily: font,
              fontWeight: 600,
              fontSize: Math.max(15, u(18)),
              color: white,
            }}
          >
            Details
          </Text>
        </View>
      ) : null}
      {!matchday ? more.map(chip) : null}
    </View>
  );
  if (matchday) {
    const video = panel.preview;
    const stacked = w - video.width - 3 * pad < Math.min(385, w * 0.72);
    const tight = h < 625;
    const heroH = Math.max(
      stacked ? 0 : video.height,
      tight ? 153 : Math.max(184, u(218)),
    );
    const badge = tight ? 30 : 38;
    const headlineSize = Math.max(
      18,
      Math.min(
        u(tight ? 23 : 30),
        Math.floor((stacked ? w : w - video.width) * 0.06),
      ),
    );
    const rowSize = cardHeight + cardGap;
    const browsing =
      panel.rail.visible && (panel.rail.expanded || panel.tabsFocused);
    const close = panel.rail.rows.find((row) => row.selected);
    const groupHeight = Math.max(48, Math.round(50 * t.scale));
    const groupWidth = Math.min(
      Math.round(260 * t.scale),
      w - panel.rail.width,
    );
    const gridHeight =
      h -
      (stacked ? video.height + pad : 0) -
      heroH -
      3 * pad -
      Math.max(48, u(58)) -
      Math.max(48, u(62));
    const visibleRows = Math.max(
      1,
      Math.floor((gridHeight + cardGap) / rowSize),
    );
    const heroColor = base.slice(0, 7);
    const matchup = (
      <View
        style={{
          height: heroH,
          flex: stacked ? undefined : 1,
          flexShrink: 0,
          minWidth: 0,
          backgroundColor: base,
          borderRadius: u(14),
          overflow: "hidden",
          justifyContent: "space-between",
          paddingVertical: tight ? 6 : u(14),
          paddingHorizontal: u(stacked ? 15 : 23),
        }}
      >
        {stadium && video.playing ? (
          <View
            style={{
              position: "absolute",
              top: 0,
              left: 0,
              right: 0,
              bottom: 0,
              pointerEvents: "none",
            }}
          >
            <Image
              src={stadium}
              accessible={false}
              style={{ width: "100%", height: "100%", objectFit: "cover" }}
            />
            <View
              style={{
                position: "absolute",
                top: 0,
                left: 0,
                right: 0,
                bottom: 0,
                backgroundImage: `linear-gradient(to right, ${heroColor} 0%, ${heroColor}F5 24%, ${heroColor}D8 56%, ${heroColor}40 100%)`,
              }}
            />
          </View>
        ) : null}
        <View
          style={{ flexDirection: "row", alignItems: "center", gap: u(12) }}
        >
          {event?.live ? (
            <View
              style={{
                backgroundColor: "#BD353B",
                borderRadius: 5,
                paddingHorizontal: u(9),
                paddingVertical: 3,
              }}
            >
              <Text
                style={{
                  color: white,
                  fontSize: Math.max(12, u(14)),
                  fontWeight: 700,
                  fontFamily: font,
                }}
              >
                LIVE
              </Text>
            </View>
          ) : null}
          <Text
            testID="sports-event-time"
            style={{
              flex: 1,
              fontSize: Math.max(14, u(17)),
              fontWeight: 600,
              color: white,
              fontFamily: font,
              numberOfLines: 1,
              textOverflow: "ellipsis",
            }}
          >
            {[
              event?.competition,
              event?.live ? event.phase.replace(/^Live · /, "") : event?.phase,
            ]
              .filter(Boolean)
              .join("  ·  ") || panel.title}
          </Text>
        </View>
        <View
          testID="sports-focused-event"
          style={{ gap: u(4), width: stacked || w < 1000 ? "100%" : "68%" }}
        >
          {sides.length ? (
            sides.map((side, j) => (
              <View
                style={{
                  flexDirection: "row",
                  alignItems: "center",
                  gap: u(12),
                }}
              >
                {crest(side, badge)}
                <Text
                  style={{
                    fontFamily: font,
                    fontSize: headlineSize,
                    fontWeight: 700,
                    color: white,
                    numberOfLines: 1,
                    textOverflow: "ellipsis",
                    flex: 1,
                  }}
                >
                  {side.name}
                </Text>
                {scores[j] ? (
                  <Text
                    style={{
                      fontFamily: font,
                      fontSize: headlineSize,
                      fontWeight: 700,
                      color: accent,
                      numberOfLines: 1,
                    }}
                  >
                    {scores[j]}
                  </Text>
                ) : null}
              </View>
            ))
          ) : (
            <Text
              style={{
                fontFamily: font,
                fontSize: headlineSize,
                color: white,
                fontWeight: 600,
                numberOfLines: 2,
              }}
            >
              {event ? title : panel.emptyMessage || panel.fixtureStatus}
            </Text>
          )}
        </View>
        <View
          style={{ flexDirection: "row", alignItems: "center", gap: u(18) }}
        >
          {controls()}
          {w > 940 ? (
            <Text
              testID="sports-watch-state"
              style={{
                fontSize: u(16),
                fontFamily: font,
                color: muted,
                flex: 1,
                numberOfLines: 2,
              }}
            >
              {panel.watchState || panel.fixtureStatus}
            </Text>
          ) : null}
        </View>
      </View>
    );
    return (
      <View
        testID="tsx-sports-matchday"
        style={{ width: w, height: h, flexShrink: 0, overflow: "hidden" }}
      >
        {/* Keep the native video cutout aligned with the guide's preview rectangle. */}
        <View
          accessible={false}
          style={{
            position: "absolute",
            top: 0,
            left: 0,
            right: 0,
            height: pad,
            backgroundColor: ink,
          }}
        />
        <View
          accessible={false}
          style={{
            position: "absolute",
            top: pad,
            left: 0,
            width: pad,
            height: video.height,
            backgroundColor: ink,
          }}
        />
        <View
          accessible={false}
          style={{
            position: "absolute",
            top: pad,
            left: pad + video.width,
            right: 0,
            height: video.height,
            backgroundColor: ink,
          }}
        />
        <View
          accessible={false}
          style={{
            position: "absolute",
            top: pad + video.height,
            left: 0,
            right: 0,
            bottom: 0,
            backgroundColor: ink,
          }}
        />
        <View
          style={{
            flexDirection: stacked ? "column" : "row",
            padding: pad,
            gap: pad,
            flexShrink: 0,
          }}
        >
          <View
            style={{ width: video.width, height: video.height, flexShrink: 0 }}
          >
            {preview()}
          </View>
          {matchup}
        </View>
        {browsing ? (
          <View
            testID="matchday-navigation"
            style={{
              flex: 1,
              minHeight: 0,
              flexDirection: "row",
              backgroundColor: ink,
            }}
          >
            <View style={{ width: panel.rail.width, flexShrink: 0 }}>
              {navigation()}
            </View>
            {groupWidth >= 110 ? (
              <Scroll
                testID="matchday-groups"
                scrollbar
                style={{
                  width: groupWidth,
                  flexShrink: 0,
                  backgroundColor: base,
                }}
                ref={(node: ScrollRef | null) => {
                  if (node)
                    node.scrollTo({
                      y: Math.max(0, (selected - 2) * groupHeight),
                      animated: false,
                    });
                }}
              >
                <View style={{ paddingHorizontal: 6, paddingVertical: 8 }}>
                  {groups.map((group) => (
                    <View
                      testID={group.id}
                      accessible
                      role="tab"
                      accessibilityLabel={group.title}
                      accessibilityState={{ selected: group.active }}
                      onPress={() =>
                        send(
                          group.active && close ? close.action : group.action,
                        )
                      }
                      onLongPress={
                        group.detailsAction
                          ? () => send(group.detailsAction)
                          : undefined
                      }
                      onContextMenu={
                        group.detailsAction
                          ? () => send(group.detailsAction)
                          : undefined
                      }
                      class="hover:bg-[#FFFFFF20]"
                      style={{
                        height: groupHeight,
                        justifyContent: "center",
                        paddingHorizontal: 14,
                        borderRadius: 7,
                        backgroundColor: group.active ? main : clear,
                      }}
                    >
                      <Text
                        style={{
                          fontFamily: font,
                          fontSize: Math.max(16, panel.rail.textSize),
                          fontWeight: group.active ? 700 : 500,
                          color: group.active ? white : muted,
                          numberOfLines: 1,
                          textOverflow: "ellipsis",
                        }}
                      >
                        {group.title}
                      </Text>
                    </View>
                  ))}
                </View>
              </Scroll>
            ) : null}
            {close ? (
              <View
                style={{
                  flex: 1,
                  paddingHorizontal: pad,
                  backgroundColor: ink,
                  overflow: "hidden",
                }}
              >
                <View
                  testID="sports-drawer-dismiss"
                  accessible
                  role="button"
                  accessibilityLabel="Close navigation"
                  onPress={() => send(close.action)}
                  style={{
                    height: Math.max(50, u(60)),
                    justifyContent: "center",
                  }}
                >
                  <Text
                    style={{
                      fontFamily: font,
                      fontSize: u(22),
                      fontWeight: 700,
                      color: white,
                      numberOfLines: 1,
                    }}
                  >
                    {panel.title}
                  </Text>
                </View>
                <Scroll scrollbar style={{ flex: 1, minHeight: 0 }}>
                  <View
                    style={{
                      flexDirection: "row",
                      flexWrap: "wrap",
                      gap: cardGap,
                    }}
                  >
                    {raw.map(card)}
                  </View>
                </Scroll>
              </View>
            ) : null}
          </View>
        ) : null}
        {browsing ? null : (
          <View
            style={{
              flex: 1,
              minHeight: 0,
              backgroundColor: ink,
              paddingHorizontal: pad,
            }}
          >
            <View
              style={{
                flexDirection: "row",
                height: Math.max(48, u(58)),
                alignItems: "center",
                gap: u(5),
                borderBottomWidth: 1,
                borderBottomColor: "#FFFFFF1A",
              }}
            >
              {tabs()}
              {refresh && w >= 650 ? chip(refresh) : null}
              {search ? chip(search) : null}
            </View>
            <View
              testID="sports-spotlight-strip"
              style={{ flex: 1, minHeight: 0, paddingBottom: pad }}
            >
              <View
                style={{
                  flexDirection: "row",
                  height: Math.max(48, u(62)),
                  alignItems: "center",
                  gap: u(8),
                }}
              >
                <Text
                  style={{
                    flexShrink: 1,
                    fontSize: Math.max(17, u(23)),
                    color: white,
                    fontFamily: font,
                    fontWeight: 700,
                    numberOfLines: 1,
                  }}
                >
                  {panel.title}
                </Text>
                {w > 740 && raw.length ? (
                  <Text
                    style={{ color: muted, fontFamily: font, fontSize: u(16) }}
                  >
                    {String(raw.length)}
                  </Text>
                ) : null}
                <View style={{ flex: 1 }} />
                {more.map(chip)}
                {now && w >= 500 ? chip(now) : null}
                {toggle ? chip(toggle) : null}
              </View>
              {raw.length ? (
                <Scroll
                  scrollbar
                  style={{ flex: 1, minHeight: 0 }}
                  ref={(node: ScrollRef | null) => {
                    if (node && panel.cardsFocused)
                      node.scrollTo({
                        y: Math.max(
                          0,
                          (Math.floor(at / columns) - visibleRows + 1) *
                            rowSize,
                        ),
                        animated: false,
                      });
                  }}
                >
                  <View
                    style={{
                      flexDirection: "row",
                      flexWrap: "wrap",
                      width: w - 2 * pad,
                      gap: cardGap,
                    }}
                  >
                    {raw.map(card)}
                  </View>
                  {panel.nextSchedule ? (
                    <View
                      accessible
                      role="button"
                      onPress={() => send(panel.nextSchedule!.action)}
                      style={{ paddingVertical: pad }}
                    >
                      <Text
                        style={{
                          fontFamily: font,
                          color: accent,
                          fontSize: Math.max(16, u(18)),
                        }}
                      >
                        {panel.nextSchedule.label}
                      </Text>
                    </View>
                  ) : null}
                </Scroll>
              ) : (
                <Text
                  style={{
                    fontSize: Math.max(16, u(18)),
                    fontFamily: font,
                    color: muted,
                  }}
                >
                  {panel.fixtureStatus || panel.emptyMessage}
                </Text>
              )}
            </View>
          </View>
        )}
      </View>
    );
  }

  return (
    <View
      testID="tsx-sports-spotlight"
      style={{
        width: w,
        height: h,
        flexShrink: 0,
        minWidth: 0,
        minHeight: 0,
        overflow: "hidden",
        backgroundColor: ink,
      }}
    >
      {SpotlightArt(t)}
      <View
        style={{
          height: headerHeight,
          flexShrink: 0,
          flexDirection: "row",
          marginHorizontal: pad,
          gap: u(24),
          alignItems: "center",
        }}
      >
        <View
          style={{
            flexDirection: "row",
            alignItems: "center",
            gap: u(10),
            minHeight: 44,
          }}
        >
          {icon("tv", 32, accent)}
          <Text
            style={{
              fontFamily: font,
              fontSize: u(30),
              letterSpacing: -1,
              fontWeight: 800,
              color: white,
            }}
          >
            Patina
          </Text>
        </View>
        {tabs()}
        {refresh ? chip(refresh) : null}
        {search ? chip(search) : null}
        <View
          accessible
          role="button"
          accessibilityLabel="Back"
          onPress={() => send(panel.back)}
          style={{
            width: Math.max(44, u(44)),
            height: Math.max(44, u(44)),
            backgroundColor: "#FFFFFF16",
            alignItems: "center",
            justifyContent: "center",
            borderRadius: Math.max(22, u(22)),
          }}
        >
          {icon("back")}
        </View>
      </View>
      <View
        style={{
          flex: tall ? undefined : 1,
          flexShrink: 0,
          justifyContent: "center",
          marginLeft: pad,
          width: tall ? w - pad * 2 : w * 0.48,
          minHeight: 0,
          marginTop: tall ? heroTop - headerHeight : 0,
          gap: u(tall ? 14 : 20),
        }}
      >
        <View
          style={{ flexDirection: "row", alignItems: "center", gap: u(13) }}
        >
          <View
            style={{
              backgroundColor: main,
              borderRadius: u(5),
              paddingHorizontal: u(11),
              paddingVertical: u(5),
            }}
          >
            <Text
              style={{
                fontFamily: font,
                color: white,
                fontWeight: 700,
                fontSize: Math.max(13, u(16)),
                numberOfLines: 1,
              }}
            >
              {event?.competition || "Patina"}
            </Text>
          </View>
          <Text
            testID="sports-event-time"
            style={{
              flex: 1,
              color: white,
              fontFamily: font,
              fontWeight: 600,
              fontSize: Math.max(13, u(17)),
              numberOfLines: 1,
            }}
          >
            {event?.phase || panel.fixtureStatus}
          </Text>
        </View>
        <View testID="sports-focused-event" style={{ gap: u(6) }}>
          {sides.length ? (
            sides.map((s, j) => (
              <View
                style={{
                  flexDirection: "row",
                  alignItems: "center",
                  gap: u(17),
                }}
              >
                {crest(s, 69)}
                <Text
                  style={{
                    flex: 1,
                    color: white,
                    fontFamily: headline,
                    fontWeight: 700,
                    fontSize: u(big),
                    letterSpacing: -0.6,
                    numberOfLines: 1,
                    textOverflow: "ellipsis",
                    textTransform: "uppercase",
                  }}
                >
                  {s.name}
                </Text>
                {scores[j] ? (
                  <Text
                    style={{
                      fontFamily: headline,
                      fontSize: u(big),
                      fontWeight: 700,
                      color: accent,
                    }}
                  >
                    {scores[j]}
                  </Text>
                ) : null}
              </View>
            ))
          ) : (
            <Text
              style={{
                fontFamily: headline,
                fontWeight: 700,
                fontSize: u(56),
                color: white,
                numberOfLines: 2,
              }}
            >
              {title}
            </Text>
          )}
        </View>
        {controls()}
        <Text
          testID="sports-watch-state"
          style={{
            fontFamily: font,
            color: muted,
            fontSize: Math.max(13, u(16)),
            numberOfLines: 2,
          }}
        >
          {(event ? panel.watchState : panel.emptyMessage) ||
            panel.fixtureStatus}
        </Text>
      </View>
      <View
        testID="sports-spotlight-strip"
        style={{
          marginLeft: pad,
          marginTop: tall ? u(portrait ? 36 : 22) : 0,
          flex: tall ? 1 : undefined,
          minHeight: 0,
          justifyContent: "flex-start",
          paddingBottom: u(20),
          gap: u(12),
        }}
      >
        <View
          style={{
            flexDirection: "row",
            alignItems: "center",
            gap: u(12),
            paddingRight: pad,
          }}
        >
          <Text
            style={{
              fontFamily: font,
              fontSize: u(25),
              fontWeight: 700,
              color: white,
              numberOfLines: 1,
            }}
          >
            {panel.title}
          </Text>
          <Text
            style={{ fontFamily: font, fontSize: u(17), color: muted, flex: 1 }}
          >
            {raw.length ? "·  " + String(raw.length) : ""}
          </Text>
          {now ? chip(now) : null}
          {toggle ? chip(toggle) : null}
          {raw.length > columns && w >= 640 ? jump(-1) : null}
          {raw.length > columns && w >= 640 ? jump(1) : null}
        </View>
        {grid && raw.length ? (
          <Scroll
            scrollbar
            style={{ flex: 1, minHeight: 0, marginRight: pad }}
            ref={(node: ScrollRef | null) => {
              if (node)
                node.scrollTo({
                  y: Math.max(
                    0,
                    (Math.floor(at / 2) - 1) * (cardHeight + cardGap),
                  ),
                  animated: false,
                });
            }}
          >
            <View
              style={{
                flexDirection: "row",
                flexWrap: "wrap",
                gap: cardGap,
                width: w - 2 * pad,
              }}
            >
              {raw.map(card)}
            </View>
          </Scroll>
        ) : raw.length ? (
          <Scroll
            horizontal
            scrollbar={false}
            style={{ height: cardHeight, flexShrink: 0 }}
            ref={(node: ScrollRef | null) => {
              if (node)
                node.scrollTo({
                  x: Math.max(0, (at - 1) * (cardWidth + cardGap)),
                  animated: false,
                });
            }}
          >
            <View
              style={{ flexDirection: "row", gap: cardGap, paddingRight: pad }}
            >
              {raw.map(card)}
            </View>
          </Scroll>
        ) : null}
        {panel.nextSchedule ? (
          <View
            accessible
            role="button"
            onPress={() => send(panel.nextSchedule!.action)}
          >
            <Text style={{ color: accent, fontFamily: font, fontSize: u(16) }}>
              {panel.nextSchedule.label}
            </Text>
          </View>
        ) : null}
      </View>
    </View>
  );
}
