import { Scroll, Text, View, type ViewRef } from "nsh";
import type {
  Browse,
  Command,
  Control,
  Detail,
  Guide,
  Recordings,
  Views,
} from "./ViewSDK";

export const api = 5;

type Theme = Browse["theme"];
type ButtonProps = {
  id: string;
  theme: Theme;
  label: string;
  accessibleName?: string;
  run?: Command;
  focused?: boolean;
  selected?: boolean;
  destructive?: boolean;
};

// A frame can be replaced before its first layout.
function afterLayout(focused?: boolean) {
  let node: ViewRef | null = null;
  return {
    ref: focused
      ? (current: ViewRef | null) => {
          node = current;
        }
      : undefined,
    onLayout: focused
      ? () => {
          node?.reveal({
            horizontal: "nearest",
            vertical: "nearest",
            animated: false,
          });
          node = null;
        }
      : undefined,
  };
}

function drawButton({
  id,
  theme,
  label,
  accessibleName,
  run,
  focused,
  selected,
  destructive,
}: ButtonProps) {
  if (!run && !label) return null;
  const reveal = afterLayout(focused);
  return (
    <View
      testID={id}
      accessible
      role="button"
      accessibilityLabel={accessibleName ?? label}
      accessibilityState={{ disabled: !run, selected: !!selected }}
      onPress={run}
      ref={reveal.ref}
      onLayout={reveal.onLayout}
      style={{
        minHeight: 44,
        flexShrink: 0,
        paddingHorizontal: 12,
        paddingVertical: 5,
        borderWidth: 2,
        borderRadius: 7,
        borderColor: focused || selected ? theme.accent : theme.background,
        backgroundColor: focused ? theme.accent : theme.background,
        justifyContent: "center",
      }}
    >
      <Text
        style={{
          color: focused ? theme.background : run ? theme.accent : theme.muted,
          fontSize: 15,
          fontWeight: focused || selected ? "700" : "500",
          numberOfLines: 1,
        }}
      >
        {destructive ? "! " + label : label}
      </Text>
    </View>
  );
}

function drawAction({
  id,
  theme,
  control,
  fallback,
}: {
  id: string;
  theme: Theme;
  control?: Control;
  fallback?: string;
}) {
  if (!control) return null;
  return drawButton({
    id: id,
    theme: theme,
    label: control.label || (control.run ? fallback || "Action" : ""),
    run: control.run,
    focused: control.focused,
    selected: control.selected,
    destructive: control.destructive,
  });
}

function drawStep({
  id,
  label,
  theme,
  run,
}: {
  id: string;
  label: string;
  theme: Theme;
  run?: Command;
}) {
  return run
    ? drawButton({ id: id, theme: theme, label: label, run: run })
    : null;
}

function drawTitle({
  theme,
  text,
  size = 29,
}: {
  theme: Theme;
  text: string;
  size?: number;
}) {
  return (
    <Text
      accessible
      role="header"
      style={{
        color: theme.text,
        fontSize: size,
        fontWeight: "700",
        numberOfLines: 1,
      }}
    >
      {text}
    </Text>
  );
}

function drawNote({ theme, text }: { theme: Theme; text: string }) {
  return text ? (
    <Text style={{ color: theme.muted, fontSize: 15, numberOfLines: 1 }}>
      {text}
    </Text>
  ) : null;
}

function drawBody({ theme, text }: { theme: Theme; text: string }) {
  return text ? (
    <Text style={{ color: theme.text, fontSize: 16 }}>{text}</Text>
  ) : null;
}

function drawHeader({
  id,
  label,
  theme,
  close,
}: {
  id: string;
  label: string;
  theme: Theme;
  close: Control;
}) {
  return (
    <View
      style={{
        flexDirection: "row",
        alignItems: "center",
        paddingHorizontal: 16,
        paddingVertical: 6,
        gap: 9,
      }}
    >
      {drawAction({
        id: id + "-close",
        theme: theme,
        control: close,
        fallback: "‹ Back",
      })}
      <View style={{ width: 2, height: 23, backgroundColor: theme.accent }} />
      <View style={{ flex: 1, minWidth: 0 }}>
        {drawTitle({ theme: theme, text: label, size: 21 })}
      </View>
    </View>
  );
}

function drawPager({
  id,
  theme,
  previous,
  next,
}: {
  id: string;
  theme: Theme;
  previous?: Command;
  next?: Command;
}) {
  return previous || next ? (
    <View
      style={{
        flexDirection: "row",
        flexWrap: "wrap",
        alignItems: "center",
        gap: 4,
      }}
    >
      {drawStep({
        id: id + "-previous",
        label: "‹ Previous",
        theme: theme,
        run: previous,
      })}
      {drawStep({ id: id + "-next", label: "Next ›", theme: theme, run: next })}
    </View>
  ) : null;
}

function progressOf(
  completed: boolean,
  position?: number | null,
  duration?: number | null,
) {
  if (completed) return 100;
  if (
    typeof position !== "number" ||
    typeof duration !== "number" ||
    !Number.isFinite(position) ||
    !Number.isFinite(duration) ||
    position <= 0 ||
    duration <= 0
  )
    return 0;
  return Math.max(1, Math.min(99, Math.floor((position / duration) * 100)));
}

function drawProgress({ theme, value }: { theme: Theme; value: number }) {
  return value ? (
    <View style={{ gap: 5 }}>
      {drawNote({
        theme: theme,
        text: value === 100 ? "Watched" : `${value}% watched`,
      })}
      <View style={{ height: 2, backgroundColor: theme.muted }}>
        <View
          style={{
            height: 2,
            width: `${value}%`,
            backgroundColor: theme.accent,
          }}
        />
      </View>
    </View>
  ) : null;
}

function drawBrowseView({ f }: { f: Browse }) {
  const id = "atlas-" + f.kind;
  const { theme } = f;
  const columns =
    f.columns > 0 && Number.isFinite(f.columns)
      ? Math.max(1, Math.floor(f.columns))
      : 1;
  const range = f.cards.length
    ? `${f.offset + 1}–${f.offset + f.cards.length}`
    : "";
  const empty = f.empty || !f.cards.length;

  return (
    <View
      testID={"atlas-" + f.kind}
      style={{ flex: 1, minHeight: 0, backgroundColor: theme.background }}
    >
      {drawHeader({
        id: id,
        label: f.kind === "movies" ? "Movies" : "Shows",
        theme: theme,
        close: f.close,
      })}
      <Scroll
        style={{ flex: 1, minHeight: 0 }}
        contentStyle={{ padding: 16, gap: 13 }}
      >
        <View
          style={{
            flexDirection: "row",
            flexWrap: "wrap",
            alignItems: "center",
            gap: 4,
          }}
        >
          {f.tabs.map((tab, index) =>
            drawAction({
              id: id + "-tab-" + index,
              theme: theme,
              control: tab,
            }),
          )}
          {f.tools.map((tool, index) =>
            drawAction({
              id: id + "-tool-" + index,
              theme: theme,
              control: tool,
            }),
          )}
        </View>
        {f.searchVisible
          ? drawNote({ theme: theme, text: "Search is open" })
          : null}
        {f.heroTitle || f.heroMetadata || f.status ? (
          <View style={{ flexDirection: "row", gap: 13, paddingVertical: 8 }}>
            <View style={{ width: 3, backgroundColor: theme.accent }} />
            <View style={{ flex: 1, minWidth: 0, gap: 4 }}>
              {f.heroTitle
                ? drawTitle({ text: f.heroTitle, theme: theme })
                : null}
              {drawNote({ text: f.heroMetadata, theme: theme })}
              {drawBody({ text: f.status, theme: theme })}
            </View>
          </View>
        ) : null}
        <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 4 }}>
          {drawAction({
            id: id + "-source",
            theme: theme,
            control: f.source,
            fallback: "Source",
          })}
          {drawStep({
            id: id + "-category-previous",
            label: "‹ Category",
            theme: theme,
            run: f.previousCategory,
          })}
          {drawAction({
            id: id + "-category",
            theme: theme,
            control: f.category,
            fallback: "Categories",
          })}
          {drawStep({
            id: id + "-category-next",
            label: "Category ›",
            theme: theme,
            run: f.nextCategory,
          })}
        </View>
        <View
          style={{
            flexDirection: "row",
            flexWrap: "wrap",
            alignItems: "center",
            gap: 8,
          }}
        >
          {drawNote({
            text: [range, f.hasMore ? "More available" : ""]
              .filter(Boolean)
              .join(" · "),
            theme: theme,
          })}
          {drawPager({
            id: id,
            theme: theme,
            previous: f.previousPage,
            next: f.nextPage,
          })}
        </View>

        {Array.from(
          { length: Math.ceil(f.cards.length / columns) },
          (_, row) => (
            <View style={{ flexDirection: "row", gap: 8 }}>
              {Array.from({ length: columns }, (_, column) => {
                const index = row * columns + column;
                const card = f.cards[index];
                if (!card) return <View style={{ flex: 1, minWidth: 0 }} />;
                const value = progressOf(
                  card.completed,
                  card.positionSecs,
                  card.durationSecs,
                );
                const reveal = afterLayout(card.focused);
                return (
                  <View
                    testID={"atlas-" + f.kind + "-" + index}
                    accessible
                    role={card.select ? "button" : undefined}
                    accessibilityLabel={[
                      card.title,
                      value === 100
                        ? "Watched"
                        : value
                          ? `${value}% watched`
                          : "",
                    ]
                      .filter(Boolean)
                      .join(", ")}
                    onPress={card.select}
                    ref={reveal.ref}
                    onLayout={reveal.onLayout}
                    style={{
                      flex: 1,
                      minWidth: 0,
                      minHeight: 78,
                      justifyContent: "center",
                      padding: 10,
                      gap: 7,
                      borderWidth: 2,
                      borderRadius: 8,
                      borderColor: card.focused
                        ? theme.accent
                        : theme.background,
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
                    {drawProgress({ theme: theme, value: value })}
                  </View>
                );
              })}
            </View>
          ),
        )}
        {empty
          ? drawBody({
              theme: theme,
              text:
                f.emptyText ||
                (f.loading ? "Loading titles…" : "No titles in this view"),
            })
          : null}
        <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 4 }}>
          {drawAction({
            id: id + "-empty-action",
            theme: theme,
            control: f.emptyAction,
          })}
          {drawAction({
            id: id + "-retry",
            theme: theme,
            control: f.retry,
            fallback: "Retry",
          })}
          {drawAction({
            id: id + "-load-more",
            theme: theme,
            control: f.loadMore,
            fallback: "Load more",
          })}
        </View>
      </Scroll>
    </View>
  );
}

function drawDetailView({ f }: { f: Detail }) {
  const id = "atlas-" + f.kind;
  const { theme } = f;
  const value = progressOf(f.completed, f.positionSecs, f.durationSecs);
  return (
    <View
      testID={"atlas-" + f.kind + "-detail"}
      style={{ flex: 1, minHeight: 0, backgroundColor: theme.background }}
    >
      {drawHeader({
        id: id,
        theme: theme,
        label: f.kind === "movies" ? "Movies" : "Shows",
        close: f.close,
      })}
      <Scroll
        style={{ flex: 1, minHeight: 0 }}
        contentStyle={{ padding: 16, gap: 15 }}
      >
        <View style={{ flexDirection: "row", gap: 13, paddingVertical: 6 }}>
          <View style={{ width: 3, backgroundColor: theme.accent }} />
          <View style={{ flex: 1, minWidth: 0, gap: 6 }}>
            {drawTitle({ text: f.title, theme: theme, size: 34 })}
            {drawNote({ text: f.metadata, theme: theme })}
            {drawBody({ text: f.plot, theme: theme })}
            {drawBody({ text: f.status, theme: theme })}
            {drawProgress({ theme: theme, value: value })}
          </View>
        </View>

        {f.actions.length ? (
          <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 5 }}>
            {f.actions.map((control, index) =>
              drawAction({
                id: id + "-action-" + index,
                theme: theme,
                control: control,
              }),
            )}
          </View>
        ) : null}

        {f.seasons.length || f.previousSeason || f.nextSeason ? (
          <View style={{ gap: 6 }}>
            {drawTitle({ theme: theme, text: "Seasons", size: 20 })}
            {drawPager({
              id: id + "-season",
              theme: theme,
              previous: f.previousSeason,
              next: f.nextSeason,
            })}
            <Scroll
              horizontal
              contentStyle={{
                flexDirection: "row",
                gap: 6,
                paddingVertical: 3,
              }}
            >
              {f.seasons.map((season, index) =>
                drawAction({
                  id: id + "-season-" + index,
                  theme: theme,
                  control: season,
                }),
              )}
            </Scroll>
          </View>
        ) : null}
        {f.episodes.length || f.previousPage || f.nextPage ? (
          <View style={{ gap: 6 }}>
            {f.kind === "shows"
              ? drawTitle({ theme: theme, text: "Episodes", size: 20 })
              : null}
            {drawPager({
              id: id,
              theme: theme,
              previous: f.previousPage,
              next: f.nextPage,
            })}
            {f.episodes.length ? (
              <Scroll
                horizontal
                contentStyle={{
                  flexDirection: "row",
                  gap: 8,
                  paddingVertical: 3,
                }}
              >
                {f.episodes.map((episode, index) => {
                  const episodeId = id + "-episode-" + index;
                  const progress = progressOf(
                    episode.completed,
                    episode.positionSecs,
                    episode.durationSecs,
                  );
                  const reveal = afterLayout(episode.focused);
                  return (
                    <View
                      ref={reveal.ref}
                      onLayout={reveal.onLayout}
                      style={{
                        width: 206,
                        padding: 9,
                        gap: 5,
                        borderWidth: 2,
                        borderRadius: 8,
                        borderColor: episode.focused
                          ? theme.accent
                          : theme.background,
                      }}
                    >
                      <View
                        testID={episodeId}
                        accessible
                        role={
                          episode.select || episode.run ? "button" : undefined
                        }
                        accessibilityLabel={episode.label}
                        accessibilityState={{ selected: episode.selected }}
                        onPress={episode.select ?? episode.run}
                        style={{ minHeight: 44, justifyContent: "center" }}
                      >
                        <Text
                          style={{
                            color: episode.selected ? theme.accent : theme.text,
                            fontSize: 17,
                            fontWeight: "700",
                            numberOfLines: 1,
                          }}
                        >
                          {episode.label}
                        </Text>
                      </View>
                      {drawProgress({ theme: theme, value: progress })}
                      {episode.select && episode.run
                        ? drawButton({
                            id: episodeId + "-play",
                            theme: theme,
                            label: "Play",
                            accessibleName: "Play " + episode.label,
                            run: episode.run,
                          })
                        : null}
                    </View>
                  );
                })}
              </Scroll>
            ) : null}
          </View>
        ) : null}
      </Scroll>
    </View>
  );
}

function renderMedia(f: Browse | Detail) {
  return f.page === "detail"
    ? drawDetailView({ f: f })
    : drawBrowseView({ f: f });
}

function renderRecordings(f: Recordings) {
  const id = "atlas-recordings";
  const { theme } = f;
  const range = f.items.length
    ? `${f.offset + 1}–${f.offset + f.items.length}`
    : "";
  return (
    <View
      testID={"atlas-" + f.kind}
      style={{ flex: 1, minHeight: 0, backgroundColor: theme.background }}
    >
      {drawHeader({
        id: id,
        label: f.title || "Recordings",
        theme: theme,
        close: f.close,
      })}
      <Scroll
        style={{ flex: 1, minHeight: 0 }}
        contentStyle={{ padding: 16, gap: 11 }}
      >
        <View
          style={{
            flexDirection: "row",
            flexWrap: "wrap",
            gap: 6,
            alignItems: "center",
          }}
        >
          {drawNote({
            theme: theme,
            text: [range, f.active ? `${f.active} active` : ""]
              .filter(Boolean)
              .join(" · "),
          })}
          {drawPager({
            id: id,
            theme: theme,
            previous: f.previousPage,
            next: f.nextPage,
          })}
          {drawAction({
            id: id + "-return",
            theme: theme,
            control: f.returnToPlayer,
            fallback: "Return to player",
          })}
        </View>
        {drawBody({ theme: theme, text: f.status })}
        {drawBody({ theme: theme, text: f.error })}
        {f.notice ? (
          <View style={{ flexDirection: "row", gap: 12, paddingVertical: 5 }}>
            <View style={{ width: 3, backgroundColor: theme.accent }} />
            <View style={{ flex: 1, minWidth: 0, gap: 4 }}>
              {drawTitle({ theme: theme, text: f.notice.title, size: 19 })}
              {drawBody({ theme: theme, text: f.notice.description })}
              {f.notice.lines.map((line) =>
                drawBody({ theme: theme, text: line }),
              )}
            </View>
          </View>
        ) : null}
        {drawBody({ theme: theme, text: f.requirements })}
        {f.focusedTitle
          ? drawTitle({ theme: theme, text: f.focusedTitle, size: 20 })
          : null}
        {drawBody({ theme: theme, text: f.focusedStatus })}
        <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 5 }}>
          {f.actions.map((action, index) =>
            drawAction({
              id: id + "-action-" + index,
              theme: theme,
              control: action,
            }),
          )}
        </View>
        {f.items.map((item, index) => {
          const context = [
            item.statusLabel,
            item.channelName,
            item.dateLabel,
            item.timeSpan,
          ]
            .filter(Boolean)
            .join(" · ");
          const itemId = id + "-" + index;
          const reveal = afterLayout(item.focused);
          return (
            <View
              ref={reveal.ref}
              onLayout={reveal.onLayout}
              style={{
                flexDirection: "row",
                alignItems: "center",
                gap: 6,
                borderWidth: 2,
                borderRadius: 8,
                borderColor: item.focused ? theme.accent : theme.background,
              }}
            >
              <View
                testID={itemId}
                accessible
                role={item.select ? "button" : undefined}
                accessibilityLabel={
                  context ? item.title + ", " + context : item.title
                }
                onPress={item.select}
                style={{
                  flex: 1,
                  minWidth: 0,
                  minHeight: 57,
                  justifyContent: "center",
                  gap: 3,
                  padding: 8,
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
                  {item.title}
                </Text>
                {drawNote({ theme: theme, text: context })}
              </View>
              {item.options
                ? drawButton({
                    id: itemId + "-options",
                    label: "Options",
                    accessibleName: "Options for " + item.title,
                    theme: theme,
                    run: item.options,
                  })
                : null}
            </View>
          );
        })}
        {!f.items.length
          ? drawBody({
              theme: theme,
              text: f.emptyMessage || "No recordings in this view",
            })
          : null}
      </Scroll>
    </View>
  );
}

function drawGuideSummary({ f }: { f: Guide }) {
  const { theme } = f;
  const context = [f.channel, f.timeSpan, f.source].filter(Boolean).join(" · ");
  const next = [f.next.title, f.next.timeSpan].filter(Boolean).join(" · ");
  return (
    <View style={{ paddingHorizontal: 14, paddingVertical: 8, gap: 4 }}>
      {drawNote({ theme: theme, text: f.time ? "Guide · " + f.time : "Guide" })}
      {f.title ? drawTitle({ text: f.title, theme: theme, size: 24 }) : null}
      {drawNote({ theme: theme, text: context })}
      {drawBody({ theme: theme, text: f.description })}
      {next ? drawNote({ theme: theme, text: "Next · " + next }) : null}
    </View>
  );
}

function renderGuide(f: Guide) {
  const id = "atlas-guide";
  const { theme, preview } = f;
  const hasPreview = preview.width > 0 && preview.height > 0;
  const previewLeft = Math.max(0, preview.x);
  const previewTop = Math.max(0, preview.y);
  const summaryBeside =
    hasPreview && previewLeft >= 244 && preview.height >= 122;

  return (
    <View testID={"atlas-" + f.kind} style={{ flex: 1, minHeight: 0 }}>
      {hasPreview ? (
        <View style={{ flexShrink: 0 }}>
          {previewTop ? (
            <View
              style={{ height: previewTop, backgroundColor: theme.background }}
            />
          ) : null}
          <View style={{ height: preview.height, flexDirection: "row" }}>
            {previewLeft ? (
              <View
                style={{
                  width: previewLeft,
                  flexShrink: 0,
                  overflow: "hidden",
                  backgroundColor: theme.background,
                }}
              >
                {summaryBeside ? (
                  <Scroll style={{ flex: 1, minHeight: 0 }}>
                    {drawGuideSummary({ f: f })}
                  </Scroll>
                ) : null}
              </View>
            ) : null}
            <View
              testID={id + "-preview"}
              accessible={!!preview.open}
              role={preview.open ? "button" : undefined}
              accessibilityLabel={
                preview.playing
                  ? "Open playing preview"
                  : "Open programme preview"
              }
              onPress={preview.open}
              style={{
                width: preview.width,
                height: preview.height,
                flexShrink: 0,
                backgroundColor: "transparent",
                borderWidth: preview.focused ? 2 : 0,
                borderColor: theme.accent,
              }}
            />
            <View
              style={{
                flex: 1,
                minWidth: 0,
                backgroundColor: theme.background,
              }}
            />
          </View>
        </View>
      ) : null}

      <Scroll
        style={{
          flex: 1,
          marginLeft: f.columnsWidth,
          minHeight: 0,
          backgroundColor: theme.background,
        }}
        contentStyle={{ paddingHorizontal: 14, paddingBottom: 14, gap: 6 }}
      >
        {!summaryBeside ? drawGuideSummary({ f: f }) : null}
        <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 4 }}>
          {drawStep({
            id: id + "-open-rail",
            label: "‹ Navigation",
            theme: theme,
            run: f.openRail,
          })}
          {drawAction({
            id: id + "-menu",
            theme: theme,
            control: f.menu,
            fallback: "Menu",
          })}
          {drawAction({
            id: "atlas-guide-groups",
            theme: theme,
            control: f.groups,
            fallback: "Groups",
          })}
          {drawAction({
            id: id + "-now",
            theme: theme,
            control: f.now,
            fallback: "Now",
          })}
          {drawStep({
            id: id + "-close-columns",
            label: "Close columns",
            theme: theme,
            run: f.closeColumns,
          })}
          {!hasPreview
            ? drawStep({
                id: id + "-preview",
                label: "Open preview",
                theme: theme,
                run: preview.open,
              })
            : null}
          {drawStep({
            id: id + "-earlier",
            label: "‹ Earlier",
            theme: theme,
            run: f.earlier,
          })}
          {drawStep({
            id: id + "-later",
            label: "Later ›",
            theme: theme,
            run: f.later,
          })}
          {drawStep({
            id: id + "-rows-up",
            label: "Previous channels",
            theme: theme,
            run: f.rowsUp,
          })}
          {drawStep({
            id: id + "-rows-down",
            label: "Next channels",
            theme: theme,
            run: f.rowsDown,
          })}
        </View>

        {f.rows.map((row, index) => {
          const rowId = "atlas-" + f.kind + "-" + index;
          const context = [row.channel, row.playing ? "Playing" : "", row.timeSpan, row.live ? "Live" : ""]
            .filter(Boolean)
            .join(" · ");
          const next = [row.next.title, row.next.timeSpan]
            .filter(Boolean)
            .join(" · ");
          const label = [row.title, context, next ? "Next " + next : ""]
            .filter(Boolean)
            .join(", ");
          const reveal = afterLayout(row.focused);
          return (
            <View
              ref={reveal.ref}
              onLayout={reveal.onLayout}
              style={{
                flexDirection: "row",
                alignItems: "center",
                gap: 6,
                borderWidth: 2,
                borderRadius: 8,
                borderColor: row.focused ? theme.accent : theme.background,
              }}
            >
              <View
                testID={rowId}
                accessible
                role={row.select ? "button" : undefined}
                accessibilityLabel={label}
                onPress={row.select}
                style={{
                  flex: 1,
                  minWidth: 0,
                  minHeight: 60,
                  padding: 7,
                  gap: 3,
                  flexDirection: "row",
                  flexWrap: "wrap",
                  alignItems: "center",
                }}
              >
                <View
                  style={{ flexGrow: 2, flexBasis: 220, minWidth: 0, gap: 3 }}
                >
                  <Text
                    style={{
                      color: theme.text,
                      fontSize: 17,
                      fontWeight: "700",
                      numberOfLines: 1,
                    }}
                  >
                    {row.title}
                  </Text>
                  {drawNote({ theme: theme, text: context })}
                </View>
                {next ? (
                  <View
                    style={{
                      flexGrow: 1,
                      flexBasis: 150,
                      minWidth: 0,
                      paddingHorizontal: 4,
                    }}
                  >
                    {drawNote({ theme: theme, text: "Next · " + next })}
                  </View>
                ) : null}
              </View>
              {row.menu
                ? drawButton({
                    id: rowId + "-menu",
                    label: "Options",
                    accessibleName: "Options for " + row.title,
                    theme: theme,
                    run: row.menu,
                  })
                : null}
            </View>
          );
        })}
        {f.emptyMessage
          ? drawBody({ theme: theme, text: f.emptyMessage })
          : null}
        {drawAction({
          id: id + "-empty-action",
          theme: theme,
          control: f.emptyAction,
        })}
      </Scroll>
    </View>
  );
}

export const views = {
  movies: renderMedia,
  shows: renderMedia,
  recordings: renderRecordings,
  guide: renderGuide,
} satisfies Views;
