import { computed, mount, signal, Text, View } from "nsh";
import { OfferButton } from "./patina-sdk/targets";
import { createTheme } from "./patina-sdk/theme";
import type { Browse, Control, Guide, Recordings } from "./patina-sdk/ViewSDK";
import {
  createHome,
  type HomeDestinationFrame,
  type HomeSportsFrame,
} from "./patina-sdk/home";

const control: Control = {
  label: "",
  focused: false,
  selected: false,
  destructive: false,
};
const nextProg = { title: "Late News", timeSpan: "22:00-22:30" };

const rev = signal(0);
const covered = signal(false);
const favSelected = signal(true);
const showSports = signal(true);
const mounted = signal(true);
const unsafeMode = signal(false);
const log = signal("idle");

const record = (entry: string) => () => log.set(entry);

const guideFrame = computed((): Guide => {
  const r = rev();
  return {
    kind: "guide",
    time: "21:00",
    keys: true,
    next: nextProg,
    channel: "Civic One",
    title: "Evening Report",
    description: "",
    timeSpan: "21:00-22:00",
    source: "Synthetic",
    emptyMessage: "",
    emptyAction: control,
    menu: control,
    now: control,
    groups: { ...control, label: "All", run: record("groups@" + r) },
    favorites: {
      ...control,
      label: "Favorites",
      selected: favSelected(),
      run: favSelected() ? undefined : record("open-favorites@" + r),
    },
    favorite: true,
    state: "ready",
    covered: covered(),
    columnsOpen: false,
    columnsWidth: 0,
    preview: { x: 0, y: 0, width: 0, height: 0, playing: true, focused: false },
    theme: { background: "#101820", text: "#ffffff", muted: "#b7c2d2", accent: "#68efcb" },
    rows: [
      {
        rowKey: "ch-1",
        channel: "Civic One",
        title: "Evening Report",
        timeSpan: "21:00-22:00",
        state: "title",
        live: true,
        playing: true,
        focused: true,
        next: nextProg,
        select: record("tune:civic@" + r),
        menu: record("menu:civic@" + r),
      },
      {
        rowKey: "ch-2",
        channel: "Harbor Sports",
        title: "Pre-Game Live",
        timeSpan: "21:00-22:00",
        state: "title",
        live: true,
        playing: false,
        focused: false,
        next: nextProg,
        select: record("tune:harbor@" + r),
      },
    ],
  };
});

const moviesFrame = computed((): Browse => {
  const r = rev();
  return {
    kind: "movies",
    page: "browse",
    offset: 0,
    total: 3,
    columns: 3,
    hasMore: false,
    theme: { background: "#101820", text: "#ffffff", muted: "#b7c2d2", accent: "#68efcb" },
    close: control,
    tabs: [],
    tools: [],
    source: control,
    category: control,
    heroTitle: "Movies",
    heroMetadata: "",
    status: "ready",
    searchVisible: false,
    loading: false,
    empty: false,
    emptyText: "",
    emptyAction: control,
    retry: control,
    loadMore: control,
    cards: [
      {
        title: "Northwind Express",
        isSeries: false,
        focused: false,
        completed: false,
        positionSecs: 1800,
        durationSecs: 5400,
        select: record("resume:northwind@" + r),
      },
      {
        title: "Finished Film",
        isSeries: false,
        focused: false,
        completed: true,
        positionSecs: 5400,
        durationSecs: 5400,
        select: record("resume:finished@" + r),
      },
    ],
  };
});

const recordingsFrame = computed((): Recordings => {
  const r = rev();
  return {
    kind: "recordings",
    offset: 0,
    total: 1,
    active: 1,
    theme: { background: "#101820", text: "#ffffff", muted: "#b7c2d2", accent: "#68efcb" },
    title: "Recordings",
    close: control,
    status: "ready",
    error: "",
    emptyMessage: "",
    requirements: "",
    focusedTitle: "",
    focusedStatus: "",
    actions: [],
    items: [
      {
        title: "City Council Replay",
        channelName: "Civic One",
        statusKind: "recorded",
        statusLabel: "Recorded",
        dateLabel: "Today",
        timeSpan: "19:00-20:00",
        durationSecs: 3600,
        reason: "",
        focused: false,
        busy: false,
        playing: false,
        select: record("rec:council@" + r),
      },
    ],
  };
});

const destinationFrame = computed((): HomeDestinationFrame => {
  const r = rev();
  return {
    title: "Radio",
    favoritesOnly: false,
    filter: record("dest-filter@" + r),
    items: [
      {
        title: "Metro Jazz",
        subtitle: "Evening Quartet",
        verb: "Listen",
        favorite: true,
        activate: record("dest:jazz@" + r),
        toggle: record("dest-toggle:jazz@" + r),
      },
      {
        title: "Unstarred Feed",
        subtitle: "Talk",
        verb: "Listen",
        favorite: false,
        activate: record("dest:unstarred@" + r),
        toggle: record("dest-toggle:unstarred@" + r),
      },
    ],
  };
});

const sportsFrame = computed((): HomeSportsFrame | undefined => {
  if (!showSports()) return undefined;
  const r = rev();
  return {
    back: record("sports:back@" + r),
    games: [
      {
        id: "g-live-followed",
        title: "Lions vs Bears",
        competition: "Premier Cup",
        active: true,
        live: true,
        followed: true,
        feedCount: 2,
        startLabel: "LIVE",
        watch: record("game:live@" + r),
        details: record("game-details:live@" + r),
      },
      {
        id: "g-upcoming-followed",
        title: "Hawks vs Rovers",
        competition: "Premier Cup",
        active: false,
        live: false,
        followed: true,
        feedCount: 3,
        startLabel: "Tomorrow 19:30",
        watch: record("game:hawks-watch@" + r),
        details: record("game:hawks-details@" + r),
      },
      {
        id: "g-upcoming-unfollowed",
        title: "Sharks vs Comets",
        competition: "Other League",
        active: false,
        live: false,
        followed: false,
        feedCount: 1,
        startLabel: "Tomorrow 21:00",
        watch: record("game:unfollowed@" + r),
        details: record("game-details:unfollowed@" + r),
      },
    ],
  };
});

function HomeView() {
  const theme = createTheme(() => guideFrame().theme);
  const home = createHome({
    guide: guideFrame,
    movies: moviesFrame,
    recordings: recordingsFrame,
    destination: destinationFrame,
    sports: sportsFrame,
  });
  const hasGames = computed(() => home.upcomingGames().items.length > 0);

  function actionTile(testID: string, label: () => string, command: () => (() => void) | undefined) {
    if (unsafeMode()) {
      return (
        <View
          testID={testID}
          accessible
          role="button"
          accessibilityLabel={label()}
          onPress={() => command()?.()}
          onTouchEnd={() => command()?.()}
          style={{ height: 32, paddingHorizontal: 8, justifyContent: "center", backgroundColor: theme().surface }}
        >
          <Text style={{ color: theme().text, fontSize: 12 }}>{label()}</Text>
        </View>
      );
    }
    return (
      <View style={{ height: 32, backgroundColor: theme().surface }}>
        <OfferButton testID={testID} label={label} command={command}>
          <View style={{ flex: 1, paddingHorizontal: 8, justifyContent: "center" }}>
            <Text style={{ color: theme().text, fontSize: 12 }}>{label()}</Text>
          </View>
        </OfferButton>
      </View>
    );
  }

  return (
    <View testID="home-root" style={{ flex: 1, gap: 6, backgroundColor: theme().background }}>
      <Text testID="home-covered">{"covered:" + home.covered()}</Text>
      <Text testID="recent-state">{"recent:" + home.recent().state + ":" + home.recent().items.length}</Text>
      <Text testID="fav-state">{"favorites:" + home.favorites().state + ":" + home.favorites().items.length}</Text>
      <Text testID="games-state">{"games:" + home.upcomingGames().state + ":" + home.upcomingGames().items.length}</Text>

      <View testID="recent-list" style={{ gap: 4 }}>
        {() =>
          home.recent().items.map((item, i) =>
            actionTile("recent-" + i, () => item.title, () => item.primary),
          )
        }
      </View>
      <View testID="fav-list" style={{ gap: 4 }}>
        {() =>
          home.favorites().items.map((item, i) =>
            actionTile("fav-" + i, () => item.title, () => item.primary),
          )
        }
        {() =>
          home.favorites().open
            ? actionTile("fav-open", () => home.favorites().openLabel ?? "Favorites", () => home.favorites().open)
            : null
        }
      </View>
      <View testID="games-list" style={{ gap: 4 }}>
        {() =>
          hasGames() ? (
            unsafeMode() ? (
              <View
                testID="game-0"
                accessible
                role="button"
                accessibilityLabel={home.upcomingGames().items[0]?.title ?? ""}
                onPress={() => home.upcomingGames().items[0]?.primary?.()}
                onTouchEnd={() => home.upcomingGames().items[0]?.primary?.()}
                style={{ height: 32, paddingHorizontal: 8, justifyContent: "center", backgroundColor: theme().surface }}
              >
                <Text style={{ color: theme().text, fontSize: 12 }}>
                  {home.upcomingGames().items[0]?.title ?? ""}
                </Text>
              </View>
            ) : (
              <View style={{ height: 32, backgroundColor: theme().surface }}>
                <OfferButton
                  testID="game-0"
                  label={() => home.upcomingGames().items[0]?.title ?? ""}
                  command={() => home.upcomingGames().items[0]?.primary}
                >
                  <View style={{ flex: 1, paddingHorizontal: 8, justifyContent: "center" }}>
                    <Text style={{ color: theme().text, fontSize: 12 }}>
                      {home.upcomingGames().items[0]?.title ?? ""}
                    </Text>
                  </View>
                </OfferButton>
              </View>
            )
          ) : null
        }
      </View>
    </View>
  );
}

const btn = (id: string, onPress: () => void) => (
  <View testID={id} accessible role="button" onPress={onPress} style={{ width: 22, height: 22 }} />
);

mount(() => (
  <View style={{ width: 420, height: 640 }}>
    <View style={{ flexDirection: "row", height: 22 }}>
      {btn("republish", () => rev.set(rev() + 1))}
      {btn("cover-on", () => covered.set(true))}
      {btn("cover-off", () => covered.set(false))}
      {btn("fav-off", () => favSelected.set(false))}
      {btn("fav-on", () => favSelected.set(true))}
      {btn("sports-off", () => showSports.set(false))}
      {btn("sports-on", () => showSports.set(true))}
      {btn("unmount", () => mounted.set(false))}
      {btn("unsafe-on", () => { log.set("idle"); unsafeMode.set(true); })}
      {btn("safe-on", () => { log.set("idle"); unsafeMode.set(false); })}
      {btn("arm-republish", () => { setTimeout(() => rev.set(rev() + 1), 120); })}
      {btn("arm-cover", () => { setTimeout(() => covered.set(true), 120); })}
    </View>
    <Text testID="log" style={{ height: 20 }}>{"log:" + log()}</Text>
    <Text testID="rev" style={{ height: 20 }}>{"rev:" + rev()}</Text>
    {() => (mounted() ? <HomeView /> : <Text testID="unmounted">unmounted</Text>)}
  </View>
));
