import { Image, Scroll, Text, View, type ScrollRef } from "nsh";
import type {
  SportsFrame,
  SportsItem,
  SportsSide,
  SportsSpotlight,
} from "./native";
import { headline, stadium } from "./SpotlightArt";

type Element = ReturnType<typeof View>;
type Props = {
  panel: SportsFrame;
  theme: SportsSpotlight;
  send: (action: number) => void;
  tabs: Element;
  tools: Element;
  actions: Element;
  crest: (side: SportsSide, n: number) => Element;
  scale: number;
};

// The host publishes minutes relative to its own clock. Do not recalculate
// event times or infer a time zone from a human-readable guide string.
function segment(e: SportsItem) {
  if (e.startsIn == null || e.endsIn == null) return;
  const start = Math.max(0, e.startsIn),
    end = Math.min(240, e.endsIn);
  if (end > start) return { start, end };
}

function conflicts(events: SportsItem[]) {
  const flagged = new Set<string>();
  const plan = events
    .filter((e) => e.followed && segment(e))
    .sort((a, b) => a.startsIn! - b.startsIn!);
  let latest: SportsItem | undefined;
  for (const e of plan) {
    if (latest && latest.endsIn! > e.startsIn!) {
      flagged.add(latest.id);
      flagged.add(e.id);
    }
    if (!latest || e.endsIn! > latest.endsIn!) latest = e;
  }
  return flagged;
}

export function sportsBoards({
  panel,
  theme: t,
  send,
  tabs,
  tools,
  actions,
  crest,
  scale,
}: Props) {
  const {
    width: w,
    height: h,
    accent,
    main,
    alt,
    panel: base,
    window: ink,
    fontFamily: font,
  } = t;
  const centre = t.board === "list",
    mosaic = t.board === "rows",
    compact = w < 700;
  const u = (n: number) => Math.round(n * scale);
  const pad = Math.max(12, Math.min(u(38), Math.floor(w * 0.028)));
  const gap = Math.max(10, u(15)),
    width = w - 2 * pad;
  const white = "#FFFFFF",
    muted = "#CCD8E6",
    clear = "#00000000";
  const events = panel.events;
  const selected = Math.max(
    0,
    events.findIndex((e) => e.active),
  );
  const game = events[selected];
  const hot = events.filter((e) => e.live).length;
  const overlap = centre ? conflicts(events) : new Set<string>();
  const columns = t.columns;
  // The remote walks the host's cells, so a pattern keeps every column at any
  // width. Where they would get too narrow to read, the page scrolls sideways.
  const cell = Math.max(
    mosaic ? Math.min(width, Math.max(200, u(230))) : 0,
    Math.floor((width - gap * (columns - 1)) / columns),
  );
  const pageWidth = columns * (cell + gap) - gap;
  const selectedRow = mosaic
    ? (game?.slotRow ?? 0)
    : Math.floor(selected / columns);
  const row = centre
    ? Math.max(88, u(compact ? 123 : 102))
    : Math.max(204, u(224));
  const top = Math.max(54, u(66)),
    bar = Math.max(48, u(56));
  const hero =
    centre && game ? Math.max(132, Math.min(Math.round(h * 0.25), u(224))) : 0;
  const axis = centre && game ? Math.max(28, u(34)) : 0;
  const labelWidth = compact ? 0 : Math.round(width * 0.43);
  const track = width - labelWidth;
  const scrollerHeight = h - top - bar - hero - axis - pad;
  const rows = Math.max(1, Math.floor((scrollerHeight + gap) / (row + gap)));
  const text = (value: string, size: number, color = white, bold = false) => (
    <Text
      style={{
        fontFamily: font,
        fontSize: Math.max(12, u(size)),
        fontWeight: bold ? 700 : 500,
        color,
        numberOfLines: 1,
        textOverflow: "ellipsis",
        flexShrink: 1,
      }}
    >
      {value}
    </Text>
  );
  const activate = (e: SportsItem) =>
    send(e.live ? e.action : e.detailsAction || e.focusAction);
  const status = (e: SportsItem) =>
    e.live ? "LIVE" : e.phase.split(" · ")[0] || e.startLabel;
  const feeds = (e: SportsItem) =>
    e.feedCount === 0
      ? "Find channel"
      : e.feedCount === 1
        ? "1 feed"
        : e.feedCount + " feeds";
  const badges = (e: SportsItem) => (
    <View style={{ flexDirection: "row", alignItems: "center", gap: u(8) }}>
      <View
        style={{
          backgroundColor: e.live ? "#BD3044" : alt,
          borderRadius: 5,
          paddingHorizontal: 8,
          paddingVertical: 3,
          flexShrink: 0,
        }}
      >
        {text(status(e), 13, white, true)}
      </View>
      {text(e.competition, 15, muted, true)}
      {e.followed ? text("★", 19, "#FFD795", true) : null}
    </View>
  );
  const safeScore = (e: SportsItem) => (panel.scoresVisible ? e.score : "");
  const deskCard = (e: SportsItem, i: number) => {
    const chosen = i === selected;
    const pair = safeScore(e).split("–");
    const detail = () => send(e.detailsAction);
    return (
      <View
        style={{
          width: cell,
          height: row,
          borderRadius: u(15),
          backgroundColor: base,
          overflow: "hidden",
          borderWidth: 2,
          borderColor: chosen ? accent : "#FFFFFF18",
        }}
      >
        {chosen ? (
          <Image
            src={stadium}
            accessible={false}
            style={{
              position: "absolute",
              width: cell,
              height: row,
              objectFit: "cover",
              opacity: 0.27,
              pointerEvents: "none",
            }}
          />
        ) : e.sides[0]?.badge ? (
          <Image
            src={e.sides[0].badge}
            accessible={false}
            style={{
              position: "absolute",
              right: -u(24),
              top: -u(25),
              width: row * 0.92,
              height: row * 0.92,
              objectFit: "contain",
              opacity: 0.1,
              pointerEvents: "none",
            }}
          />
        ) : null}
        <View
          testID={e.id}
          accessible
          role="button"
          focusable
          accessibilityLabel={[e.title, status(e), safeScore(e)].join(" ")}
          accessibilityState={{ selected: chosen }}
          onPress={() => activate(e)}
          onLongPress={detail}
          onContextMenu={detail}
          class="hover:bg-[#FFFFFF12]"
          style={{
            paddingHorizontal: u(18),
            paddingTop: u(13),
            paddingBottom: 8,
            flex: 1,
            justifyContent: "space-between",
          }}
        >
          {badges(e)}
          <View
            testID={chosen ? "sports-focused-event" : undefined}
            style={{ gap: u(5) }}
          >
            {e.sides.length === 2
              ? e.sides.map((s, j) => (
                  <View
                    style={{
                      flexDirection: "row",
                      gap: u(10),
                      alignItems: "center",
                    }}
                  >
                    {crest(s, 34)}
                    <View style={{ flex: 1 }}>
                      {text(s.name, 20, white, true)}
                    </View>
                    {pair[j] ? text(pair[j], 22, white, true) : null}
                  </View>
                ))
              : text(e.title, 20, white, true)}
          </View>
        </View>
        <View
          style={{
            flexDirection: "row",
            gap: 8,
            paddingHorizontal: u(14),
            paddingBottom: u(12),
          }}
        >
          <View
            accessible
            role="button"
            focusable
            onPress={() => activate(e)}
            class="hover:bg-[#366489]"
            style={{
              height: 44,
              flex: 1,
              borderRadius: 8,
              justifyContent: "center",
              alignItems: "center",
              backgroundColor: chosen ? accent : main,
            }}
          >
            {text(
              e.live
                ? e.feedCount
                  ? "Watch live"
                  : "Find channel"
                : "Game details",
              16,
              chosen ? "#091724" : white,
              true,
            )}
          </View>
          {e.live && e.feedCount ? (
            <View
              accessible
              role="button"
              focusable
              testID={chosen ? "sports-spotlight-details" : undefined}
              onPress={detail}
              class="hover:bg-[#415469]"
              style={{
                height: 44,
                paddingHorizontal: 14,
                borderRadius: 8,
                justifyContent: "center",
                backgroundColor: alt,
              }}
            >
              {text(feeds(e), 15, white, true)}
            </View>
          ) : null}
        </View>
      </View>
    );
  };
  const planRow = (e: SportsItem, i: number) => {
    const chosen = i === selected;
    const span = segment(e);
    const warn = overlap.has(e.id);
    const laneWidth = track - 2 * u(13);
    const detail = () => send(e.detailsAction);
    return (
      <View
        testID={e.id}
        accessible
        role="button"
        focusable
        accessibilityLabel={[
          e.title,
          status(e),
          safeScore(e),
          warn ? "Overlap" : "",
        ].join(" ")}
        accessibilityState={{ selected: chosen }}
        onPress={() => activate(e)}
        onContextMenu={detail}
        onLongPress={detail}
        class="hover:bg-[#374753]"
        style={{
          width,
          height: row,
          borderRadius: u(12),
          flexDirection: compact ? "column" : "row",
          alignItems: "center",
          backgroundColor: chosen ? main : base,
          borderWidth: 2,
          borderColor: chosen ? accent : clear,
        }}
      >
        <View
          style={{
            width: compact ? width - 4 : labelWidth - 4,
            paddingHorizontal: u(14),
            flex: compact ? 1 : undefined,
            justifyContent: "center",
            gap: 5,
          }}
        >
          <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
            {text(
              e.live ? "LIVE" : e.startLabel || status(e),
              14,
              e.live ? "#FFB7AF" : accent,
              true,
            )}
            {text(e.competition, 14, muted)}
            {e.followed ? text("★", 16, "#FFD795") : null}
            {warn ? text("Overlap", 14, "#FFE1A1", true) : null}
          </View>
          {text(e.title, 19, white, true)}
        </View>
        <View
          style={{
            width: track,
            paddingHorizontal: u(13),
            height: compact ? 38 : row - 6,
            justifyContent: "center",
          }}
        >
          <View
            style={{
              height: compact ? 20 : u(30),
              borderRadius: 6,
              backgroundColor: "#00000036",
              overflow: "hidden",
            }}
          >
            {span ? (
              <View
                style={{
                  position: "absolute",
                  top: 0,
                  bottom: 0,
                  left: Math.round((laneWidth * span.start) / 240),
                  width: Math.max(
                    3,
                    Math.round((laneWidth * (span.end - span.start)) / 240),
                  ),
                  backgroundColor: warn ? "#F2C483" : accent,
                  borderRadius: 5,
                }}
              />
            ) : null}
            {[1, 2, 3].map((n) => (
              <View
                style={{
                  position: "absolute",
                  top: 0,
                  bottom: 0,
                  left: Math.round((laneWidth * n) / 4),
                  width: 1,
                  backgroundColor: "#FFFFFF38",
                }}
              />
            ))}
            {!span ? (
              <View
                style={{
                  paddingHorizontal: 8,
                  justifyContent: "center",
                  flex: 1,
                }}
              >
                {text(e.phase || e.startLabel, 14, muted)}
              </View>
            ) : null}
          </View>
        </View>
      </View>
    );
  };
  // Each game in the host's cell, with its empty cells left empty.
  const mosaicRows = () => {
    const lines: (number | undefined)[][] = [];
    events.forEach((e, i) => {
      (lines[e.slotRow] ??= Array(columns).fill(undefined))[e.slotCol] = i;
    });
    const page = (
      <View style={{ width: pageWidth, gap }}>
        {lines.map((line) => (
          <View style={{ height: row, flexDirection: "row", gap }}>
            {line.map((i) =>
              i === undefined ? (
                <View style={{ width: cell }} />
              ) : (
                deskCard(events[i], i)
              ),
            )}
          </View>
        ))}
      </View>
    );
    if (pageWidth <= width) return page;
    return (
      <Scroll
        testID="sports-mosaic-columns"
        horizontal
        scrollbar
        style={{ width }}
        ref={(node: ScrollRef | null) => {
          if (node && panel.cardsFocused)
            node.scrollTo({
              x: Math.max(
                0,
                ((game?.slotCol ?? 0) + 1) * (cell + gap) - gap - width,
              ),
              animated: false,
            });
        }}
      >
        {page}
      </Scroll>
    );
  };
  return (
    <View
      testID={
        centre ? "sports-centre" : mosaic ? "sports-mosaic" : "sports-desk"
      }
      style={{
        width: w,
        height: h,
        backgroundColor: ink,
        paddingHorizontal: pad,
        paddingBottom: pad,
      }}
    >
      <View
        style={{
          flexDirection: "row",
          height: top,
          alignItems: "center",
          gap: u(12),
        }}
      >
        <View
          testID="sports-corner-back"
          accessible
          accessibilityLabel="Back"
          role="button"
          focusable
          onPress={() => send(panel.back)}
          class="hover:bg-[#374753]"
          style={{
            height: 46,
            width: 44,
            alignItems: "center",
            justifyContent: "center",
            borderRadius: 9,
            backgroundColor: base,
          }}
        >
          {text("‹", 32, accent, true)}
        </View>
        {tabs}
      </View>
      <View
        style={{
          height: bar,
          flexDirection: "row",
          alignItems: "center",
          gap: 8,
        }}
      >
        <Text
          style={{
            fontFamily: headline,
            color: white,
            fontSize: Math.max(20, u(30)),
            flex: 1,
            numberOfLines: 1,
          }}
        >
          {centre ? "SPORT CENTRE" : mosaic ? "SPORTS MOSAIC" : "MATCHDAY DESK"}
        </Text>
        {!compact && hot ? text(hot + " live", 16, accent, true) : null}
        {tools}
      </View>
      {centre && game ? (
        <View
          style={{
            height: hero,
            backgroundColor: base,
            borderRadius: u(14),
            overflow: "hidden",
            paddingHorizontal: u(20),
            paddingVertical: u(12),
            justifyContent: "space-between",
          }}
        >
          <Image
            src={stadium}
            accessible={false}
            style={{
              position: "absolute",
              width,
              height: hero,
              objectFit: "cover",
              opacity: 0.32,
              pointerEvents: "none",
            }}
          />
          {badges(game)}
          <View
            testID="sports-focused-event"
            style={{ flexDirection: "row", alignItems: "center", gap: u(14) }}
          >
            {!compact && game.sides.length === 2
              ? crest(game.sides[0], 42)
              : null}
            <Text
              style={{
                flex: 1,
                fontFamily: headline,
                fontSize: Math.max(
                  20,
                  Math.min(u(39), Math.floor(hero * 0.21)),
                ),
                color: white,
                numberOfLines: 1,
                textOverflow: "ellipsis",
              }}
            >
              {game.title}
            </Text>
            {text(safeScore(game), 24, white, true)}
            {!compact && game.sides.length === 2
              ? crest(game.sides[1], 42)
              : null}
          </View>
          {actions}
        </View>
      ) : null}
      {axis ? (
        <View
          testID="sports-plan-axis"
          style={{ height: axis, flexDirection: "row", alignItems: "center" }}
        >
          {!compact ? (
            <View style={{ width: labelWidth }}>
              {text("Your next four hours", 16, muted, true)}
            </View>
          ) : null}
          <View
            style={{
              width: track,
              flexDirection: "row",
              justifyContent: "space-between",
              paddingHorizontal: u(10),
            }}
          >
            {panel.hourLabels.map((hour, i) =>
              i % 2 && track < 480
                ? null
                : text(hour, 14, i === 0 ? accent : muted),
            )}
          </View>
        </View>
      ) : null}
      <Scroll
        testID="sports-spotlight-strip"
        scrollbar
        style={{ flex: 1, minHeight: 0 }}
        ref={(node: ScrollRef | null) => {
          if (node && panel.cardsFocused)
            node.scrollTo({
              y: Math.max(0, (selectedRow - rows + 1) * (row + gap)),
              animated: false,
            });
        }}
      >
        {events.length && mosaic ? (
          mosaicRows()
        ) : events.length ? (
          <View style={{ width, flexDirection: "row", flexWrap: "wrap", gap }}>
            {events.map(centre ? planRow : deskCard)}
          </View>
        ) : (
          <View style={{ paddingVertical: 20 }}>
            {text(
              panel.emptyMessage || panel.fixtureStatus || panel.watchState,
              19,
              muted,
            )}
          </View>
        )}
        {panel.nextSchedule ? (
          <View
            accessible
            role="button"
            onPress={() => send(panel.nextSchedule!.action)}
            style={{ paddingVertical: 20 }}
          >
            {text(panel.nextSchedule.label, 18, accent, true)}
          </View>
        ) : null}
      </Scroll>
    </View>
  );
}
