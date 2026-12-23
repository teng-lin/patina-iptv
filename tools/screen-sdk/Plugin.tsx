import { View, Scroll, Text } from "nsh";
import type { Library, Lineup, Palette, Screens, Shelf } from "./ScreenSDK";

export const api = 4;

function pageButton({
  id,
  label,
  action,
  theme,
}: {
  id: string;
  label: string;
  action: () => void;
  theme: Palette;
}) {
  return (
    <View
      testID={id}
      accessible
      role="button"
      accessibilityLabel={label}
      onPress={action}
      style={{
        minWidth: 68,
        minHeight: 44,
        paddingHorizontal: 9,
        alignItems: "center",
        justifyContent: "center",
      }}
    >
      <Text style={{ color: theme.accent, fontSize: 14, numberOfLines: 1 }}>
        {label}
      </Text>
    </View>
  );
}

function pageHeader({
  f,
  title,
  subtitle,
}: {
  f: Shelf | Library;
  title: string;
  subtitle: string;
}) {
  return (
    <View
      style={{
        flexDirection: "row",
        alignItems: "center",
        paddingHorizontal: 14,
        paddingVertical: 8,
        gap: 6,
      }}
    >
      <View style={{ flex: 1, minWidth: 0 }}>
        <Text
          accessible
          role="header"
          style={{
            color: f.theme.text,
            fontSize: 24,
            fontWeight: "700",
            numberOfLines: 1,
          }}
        >
          {title}
        </Text>
        {subtitle ? (
          <Text
            style={{ color: f.theme.muted, fontSize: 13, numberOfLines: 1 }}
          >
            {subtitle}
          </Text>
        ) : null}
      </View>
      {f.previousPage
        ? pageButton({
            id: "beacon-" + f.kind + "-previous",
            label: "‹ Previous",
            action: f.previousPage,
            theme: f.theme,
          })
        : null}
      {f.nextPage
        ? pageButton({
            id: "beacon-" + f.kind + "-next",
            label: "Next ›",
            action: f.nextPage,
            theme: f.theme,
          })
        : null}
    </View>
  );
}

function pageRange(offset: number, length: number) {
  if (!length) return "";
  return length === 1 ? String(offset + 1) : `${offset + 1}–${offset + length}`;
}

function movieCard({ f, index }: { f: Shelf; index: number }) {
  const card = f.cards[index]!;
  const { theme } = f;
  const position = card.positionSecs;
  const duration = card.durationSecs;
  let progress = card.completed ? 100 : 0;
  if (
    !card.completed &&
    typeof position === "number" &&
    Number.isFinite(position) &&
    position > 0 &&
    typeof duration === "number" &&
    Number.isFinite(duration) &&
    duration > 0
  ) {
    progress = Math.max(
      1,
      Math.min(99, Math.floor((position / duration) * 100)),
    );
  }
  const detail = card.completed
    ? "Watched"
    : progress
      ? `${progress}% watched`
      : card.select
        ? "Details"
        : "";

  return (
    <View
      testID={"beacon-" + f.kind + "-" + index}
      accessible
      role={card.select ? "button" : undefined}
      accessibilityLabel={[card.title, detail].filter(Boolean).join(", ")}
      onPress={card.select}
      ref={
        card.focused
          ? (node) => node?.reveal({ vertical: "nearest", animated: false })
          : undefined
      }
      style={{
        minHeight: 86,
        padding: 12,
        gap: 6,
        justifyContent: "center",
        borderRadius: 8,
        borderWidth: 2,
        borderColor: card.focused ? theme.accent : theme.background,
        backgroundColor: theme.background,
      }}
    >
      <Text
        style={{
          color: theme.text,
          fontSize: 18,
          fontWeight: "700",
          numberOfLines: 1,
        }}
      >
        {card.title}
      </Text>
      {detail ? (
        <Text
          style={{
            color: card.focused ? theme.accent : theme.muted,
            fontSize: 13,
            numberOfLines: 1,
          }}
        >
          {detail}
        </Text>
      ) : null}
      {progress ? (
        <View style={{ height: 2, backgroundColor: theme.muted }}>
          <View
            style={{
              height: 2,
              width: `${progress}%`,
              backgroundColor: theme.accent,
            }}
          />
        </View>
      ) : null}
    </View>
  );
}

function renderShelf(f: Shelf) {
  const columns = Math.max(1, Math.floor(f.columns));
  const rowCount = Math.ceil(f.cards.length / columns);
  const range = pageRange(f.offset, f.cards.length);
  const subtitle = [range, f.hasMore ? "More available" : ""]
    .filter(Boolean)
    .join(" · ");

  return (
    <View
      testID={"beacon-" + f.kind}
      style={{ flex: 1, minHeight: 0, backgroundColor: f.theme.background }}
    >
      {pageHeader({
        f,
        title: f.kind === "movies" ? "Movies" : "Shows",
        subtitle,
      })}
      <Scroll
        style={{ flex: 1, minHeight: 0 }}
        contentStyle={{ paddingHorizontal: 14, paddingBottom: 14, gap: 8 }}
      >
        {rowCount ? (
          Array.from({ length: rowCount }, (_, row) => (
            <View style={{ flexDirection: "row", gap: 8 }}>
              {Array.from({ length: columns }, (_, column) => {
                const index = row * columns + column;
                return (
                  <View style={{ flex: 1, minWidth: 0 }}>
                    {index < f.cards.length ? movieCard({ f, index }) : null}
                  </View>
                );
              })}
            </View>
          ))
        ) : (
          <Text
            style={{ color: f.theme.muted, fontSize: 16, numberOfLines: 1 }}
          >
            No titles on this page
          </Text>
        )}
      </Scroll>
    </View>
  );
}

function renderGuide(f: Lineup) {
  const { theme } = f;
  const next = [f.next.title, f.next.timeSpan].filter(Boolean).join(" · ");

  return (
    <View
      testID={"beacon-" + f.kind}
      style={{ flex: 1, minHeight: 0, backgroundColor: theme.background }}
    >
      <View style={{ paddingHorizontal: 14, paddingVertical: 9, gap: 3 }}>
        <Text
          accessible
          role="header"
          style={{
            color: theme.text,
            fontSize: 24,
            fontWeight: "700",
            numberOfLines: 1,
          }}
        >
          {f.time ? "Guide · " + f.time : "Guide"}
        </Text>
        {next ? (
          <Text style={{ color: theme.muted, fontSize: 13, numberOfLines: 1 }}>
            {"Next · " + next}
          </Text>
        ) : null}
      </View>
      <Scroll
        style={{ flex: 1, minHeight: 0 }}
        contentStyle={{ paddingHorizontal: 14, paddingBottom: 14, gap: 5 }}
      >
        {f.rows.length ? (
          f.rows.map((row, index) => {
            const context = [
              row.channel,
              row.timeSpan,
              row.live ? "Live" : "",
              !row.focused && row.next.title ? "Next · " + row.next.title : "",
            ]
              .filter(Boolean)
              .join(" · ");
            return (
              <View
                testID={"beacon-" + f.kind + "-" + index}
                accessible
                accessibilityLabel={[row.title, context]
                  .filter(Boolean)
                  .join(", ")}
                ref={
                  row.focused
                    ? (node) =>
                        node?.reveal({ vertical: "nearest", animated: false })
                    : undefined
                }
                style={{
                  minHeight: 58,
                  flexDirection: "row",
                  alignItems: "center",
                  gap: 10,
                  borderRadius: 7,
                  borderWidth: 2,
                  borderColor:
                    f.keys && row.focused ? theme.accent : theme.background,
                  paddingHorizontal: 9,
                  paddingVertical: 5,
                }}
              >
                <View
                  style={{
                    width: 3,
                    height: 31,
                    backgroundColor:
                      row.live || row.focused ? theme.accent : theme.muted,
                  }}
                />
                <View style={{ flex: 1, minWidth: 0, gap: 3 }}>
                  <Text
                    style={{
                      color: theme.text,
                      fontSize: 17,
                      fontWeight: "700",
                      numberOfLines: 1,
                    }}
                  >
                    {row.title || (row.state === "loading" ? "…" : "—")}
                  </Text>
                  <Text
                    style={{
                      color: row.focused ? theme.accent : theme.muted,
                      fontSize: 13,
                      numberOfLines: 1,
                    }}
                  >
                    {context}
                  </Text>
                </View>
              </View>
            );
          })
        ) : (
          <Text style={{ color: theme.muted, fontSize: 16, numberOfLines: 1 }}>
            No programmes in this view
          </Text>
        )}
      </Scroll>
    </View>
  );
}

function renderRecordings(f: Library) {
  const { theme } = f;
  const range = pageRange(f.offset, f.items.length);
  const subtitle = [range, f.active ? `${f.active} active` : ""]
    .filter(Boolean)
    .join(" · ");

  return (
    <View
      testID={"beacon-" + f.kind}
      style={{ flex: 1, minHeight: 0, backgroundColor: theme.background }}
    >
      {pageHeader({ f, title: "Recordings", subtitle })}
      <Scroll
        style={{ flex: 1, minHeight: 0 }}
        contentStyle={{ paddingHorizontal: 14, paddingBottom: 14, gap: 5 }}
      >
        {f.items.length ? (
          f.items.map((item, index) => {
            const context = [item.statusLabel, item.dateLabel, item.channelName]
              .filter(Boolean)
              .join(" · ");
            return (
              <View
                ref={
                  item.focused
                    ? (node) =>
                        node?.reveal({ vertical: "nearest", animated: false })
                    : undefined
                }
                style={{
                  flexDirection: "row",
                  alignItems: "center",
                  gap: 5,
                  borderRadius: 7,
                  borderWidth: 2,
                  borderColor: item.focused ? theme.accent : theme.background,
                }}
              >
                <View
                  testID={"beacon-" + f.kind + "-" + index}
                  accessible
                  role={item.select ? "button" : undefined}
                  accessibilityLabel={[item.title, context]
                    .filter(Boolean)
                    .join(", ")}
                  onPress={item.select}
                  style={{
                    flex: 1,
                    minWidth: 0,
                    minHeight: 60,
                    justifyContent: "center",
                    gap: 3,
                    paddingHorizontal: 9,
                    paddingVertical: 5,
                  }}
                >
                  <Text
                    style={{
                      color: theme.text,
                      fontSize: 17,
                      fontWeight: "700",
                      numberOfLines: 1,
                    }}
                  >
                    {item.title}
                  </Text>
                  <Text
                    style={{
                      color:
                        item.busy || item.playing || item.focused
                          ? theme.accent
                          : theme.muted,
                      fontSize: 13,
                      numberOfLines: 1,
                    }}
                  >
                    {context}
                  </Text>
                </View>
                {item.options ? (
                  <View
                    testID={"beacon-" + f.kind + "-" + index + "-options"}
                    accessible
                    role="button"
                    accessibilityLabel={"Options for " + item.title}
                    onPress={item.options}
                    style={{
                      width: 49,
                      minHeight: 44,
                      alignItems: "center",
                      justifyContent: "center",
                    }}
                  >
                    <Text
                      style={{
                        color: theme.accent,
                        fontSize: 21,
                        numberOfLines: 1,
                      }}
                    >
                      ⋯
                    </Text>
                  </View>
                ) : null}
              </View>
            );
          })
        ) : (
          <Text style={{ color: theme.muted, fontSize: 16, numberOfLines: 1 }}>
            No recordings on this page
          </Text>
        )}
      </Scroll>
    </View>
  );
}

export const screens = {
  movies: renderShelf,
  shows: renderShelf,
  guide: renderGuide,
  recordings: renderRecordings,
} satisfies Screens;
