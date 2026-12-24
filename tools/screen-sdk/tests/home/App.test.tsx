import { signal } from "nsh";
import { expect, open, test } from "nsh/test";
import type { Browse, Control, Detail, Guide, Recordings } from "./patina-sdk/ViewSDK";
import type { ChannelPage, MediaPage, Services } from "./patina-sdk/ServiceSDK";
import {
  createHome,
  type HomeDestinationFrame,
  type HomeSportsFrame,
} from "./patina-sdk/home";

const emptyControl: Control = {
  label: "",
  focused: false,
  selected: false,
  destructive: false,
};
const emptyNext = { title: "", timeSpan: "" };
const palette = { background: "#101820", text: "#ffffff", muted: "#b7c2d2", accent: "#68efcb" };

function makeGuide(overrides: Partial<Guide> = {}): Guide {
  return {
    kind: "guide",
    time: "20:00",
    keys: true,
    next: emptyNext,
    channel: "Civic One",
    title: "Evening News",
    description: "",
    timeSpan: "20:00-21:00",
    source: "Synthetic",
    emptyMessage: "",
    emptyAction: emptyControl,
    menu: emptyControl,
    now: emptyControl,
    groups: emptyControl,
    state: "ready",
    covered: false,
    columnsOpen: false,
    columnsWidth: 0,
    preview: { x: 0, y: 0, width: 0, height: 0, playing: false, focused: false },
    theme: palette,
    rows: [],
    ...overrides,
  };
}

function makeBrowse(overrides: Partial<Browse> = {}): Browse {
  return {
    kind: "movies",
    page: "browse",
    offset: 0,
    total: 0,
    columns: 4,
    hasMore: false,
    theme: palette,
    close: emptyControl,
    tabs: [],
    tools: [],
    source: emptyControl,
    category: emptyControl,
    heroTitle: "Movies",
    heroMetadata: "",
    status: "ready",
    searchVisible: false,
    loading: false,
    empty: false,
    emptyText: "",
    emptyAction: emptyControl,
    retry: emptyControl,
    loadMore: emptyControl,
    cards: [],
    ...overrides,
  };
}

test("recent/continue aggregates playing guide, in-progress movies/detail/recordings and media service with deduplication", () => {
  const calls: string[] = [];
  const guide = signal<Guide>(
    makeGuide({
      rows: [
        {
          rowKey: "live-1",
          channel: "News 24",
          title: "World Desk",
          timeSpan: "20:00-21:00",
          state: "title",
          live: true,
          playing: true,
          focused: true,
          next: { title: "Weather", timeSpan: "21:00-21:30" },
          select: () => calls.push("guide:select"),
          menu: () => calls.push("guide:menu"),
        },
      ],
    }),
  );
  const movies = signal<Browse>(
    makeBrowse({
      cards: [
        {
          title: "Northwind",
          isSeries: false,
          focused: true,
          completed: false,
          positionSecs: 900,
          durationSecs: 3600,
          select: () => calls.push("browse:northwind"),
        },
        {
          title: "Completed Film",
          isSeries: false,
          focused: false,
          completed: true,
          positionSecs: 3600,
          durationSecs: 3600,
          select: () => calls.push("browse:completed"),
        },
        {
          title: "Not Started",
          isSeries: false,
          focused: false,
          completed: false,
          positionSecs: 0,
          durationSecs: 3600,
          select: () => calls.push("browse:zero"),
        },
        {
          title: "Bad Numbers",
          isSeries: false,
          focused: false,
          completed: false,
          positionSecs: Number.NaN,
          durationSecs: Number.POSITIVE_INFINITY,
          select: () => calls.push("browse:nan"),
        },
      ],
    }),
  );
  const shows = signal<Detail>({
    kind: "shows",
    page: "detail",
    theme: palette,
    title: "Harbor Watch",
    metadata: "2026",
    plot: "",
    close: emptyControl,
    actions: [],
    status: "ready",
    statusKind: "ok",
    focusArea: "episodes",
    completed: false,
    seasons: [],
    episodes: [
      {
        ...emptyControl,
        label: "S1E2 Tide",
        completed: false,
        positionSecs: 1200,
        durationSecs: 2400,
        run: () => calls.push("detail:ep2"),
      },
      {
        ...emptyControl,
        label: "S1E1 Pilot",
        completed: true,
        positionSecs: 2400,
        durationSecs: 2400,
        run: () => calls.push("detail:ep1"),
      },
    ],
  });
  const mediaPage = signal<MediaPage | undefined>({
    movies: {
      state: "ready",
      items: [
        // Duplicate of Browse "Northwind" — must be deduplicated, keeping richer Browse entry.
        { title: "Northwind", year: 2025, durationSecs: 3600, resume: () => calls.push("service:dup") },
        { title: "Coastline", year: 2024, durationSecs: 4800, resume: () => calls.push("service:coastline") },
        // Movie without resume offer is not a continue-watching item.
        { title: "No Resume", year: 2023 },
      ],
      more: () => calls.push("service:more"),
    },
    shows: { state: "ready", items: [{ title: "Catalog Show" }] },
    recordings: {
      state: "ready",
      items: [
        {
          title: "Morning Brief",
          channel: "News 24",
          startUnix: 100,
          endUnix: 200,
          status: "recorded",
          resume: () => calls.push("service:rec"),
        },
      ],
    },
  });
  const services: Services = {
    channels: () => undefined,
    media: () => mediaPage(),
  };

  const home = createHome({
    guide: () => guide(),
    services: () => services,
    movies: () => movies(),
    shows: () => shows(),
  });

  const sec = home.recent();
  expect(sec.state).toBe("ready");
  expect(sec.items.map((i) => i.title)).toEqual(["News 24", "Northwind", "S1E2 Tide", "Coastline", "Morning Brief"]);

  // Progress math on Northwind (900 / 3600 = 0.25, remaining 2700).
  const northwind = sec.items[1]!;
  expect(northwind.progress).toBe(0.25);
  expect(northwind.remainingSecs).toBe(2700);
  northwind.primary?.();
  sec.items[0]!.primary?.();
  sec.items[2]!.primary?.();
  sec.items[3]!.primary?.();
  sec.items[4]!.primary?.();
  sec.more?.();
  expect(calls).toEqual([
    "browse:northwind",
    "guide:select",
    "detail:ep2",
    "service:coastline",
    "service:rec",
    "service:more",
  ]);
});

test("favorites respects Guide selection, never leaks All Channels, and connects Destination and ChannelPage", () => {
  const calls: string[] = [];
  const guide = signal<Guide>(
    makeGuide({
      favorites: { ...emptyControl, label: "Favorites", selected: false, run: () => calls.push("open-favs") },
      favorite: false,
      rows: [
        {
          rowKey: "c1",
          channel: "Unrelated Channel",
          title: "Show",
          timeSpan: "",
          state: "title",
          live: true,
          focused: true,
          next: emptyNext,
          select: () => calls.push("select:c1"),
        },
      ],
    }),
  );
  const destination = signal<HomeDestinationFrame | undefined>(undefined);
  const channels = signal<ChannelPage | undefined>(undefined);

  const home = createHome({
    guide: () => guide(),
    destination: () => destination(),
    services: () => ({ channels: () => channels(), media: () => undefined }),
  });

  // When Guide is NOT on Favorites and focused row is not favorite, rows must NOT leak into Favorites.
  expect(home.favorites().state).toBe("empty");
  expect(home.favorites().items).toEqual([]);
  expect(home.favorites().openLabel).toBe("Favorites");
  home.favorites().open?.();
  expect(calls).toEqual(["open-favs"]);

  // When Guide switches to Favorites selected=true, rows surface as favorites and open is absent.
  guide.set(
    makeGuide({
      favorites: { ...emptyControl, label: "Favorites", selected: true },
      rows: [
        {
          rowKey: "f1",
          channel: "Civic One",
          title: "Debate",
          timeSpan: "",
          state: "title",
          live: true,
          focused: true,
          next: { title: "Late", timeSpan: "" },
          select: () => calls.push("select:f1"),
        },
      ],
    }),
  );
  expect(home.favorites().state).toBe("ready");
  expect(home.favorites().items.map((i) => i.title)).toEqual(["Civic One"]);
  expect(home.favorites().open).toBeUndefined();
  home.favorites().items[0]!.primary?.();
  expect(calls).toEqual(["open-favs", "select:f1"]);

  // DestinationFrame favorites filter strictly to favorite: true.
  destination.set({
    title: "Radio",
    favoritesOnly: false,
    filter: () => calls.push("dest:filter"),
    items: [
      { title: "Jazz FM", subtitle: "Live", verb: "Listen", favorite: true, activate: () => calls.push("dest:jazz") },
      { title: "Other FM", subtitle: "Live", verb: "Listen", favorite: false, activate: () => calls.push("dest:other") },
    ],
  });
  expect(home.favorites().items.map((i) => i.title)).toEqual(["Jazz FM", "Civic One"]);
});

test("Favorites keeps same-name Guide channels independently selectable by row key", () => {
  const calls: string[] = [];
  const row = (rowKey: string, title: string) => ({
    rowKey,
    channel: "Civic One",
    title,
    timeSpan: "",
    state: "title" as const,
    live: true,
    focused: rowKey === "west",
    next: emptyNext,
    select: () => calls.push(rowKey),
  });
  const east = row("east", "Debate");
  const guide = signal(makeGuide({
    favorites: { ...emptyControl, selected: true },
    rows: [east, east, row("west", "Evening News")],
  }));
  const home = createHome({ guide }, { limit: 2 });
  const items = home.favorites().items;
  expect(items.map(item => item.subtitle)).toEqual(["Debate", "Evening News"]);
  expect(items[1]!.focused).toBe(true);
  items[1]!.primary?.();
  items[0]!.primary?.();
  expect(calls).toEqual(["west", "east"]);
});

test("upcoming followed games filters strictly to followed non-live games by default and supports includeLiveFollowed", () => {
  const calls: string[] = [];
  const sports = signal<HomeSportsFrame | undefined>(undefined);
  const upcomingOnly = createHome({ sports: () => sports() });
  const withLive = createHome({ sports: () => sports() }, { includeLiveFollowed: true });

  expect(upcomingOnly.upcomingGames().state).toBe("unavailable");
  expect(upcomingOnly.upcomingGames().items).toEqual([]);

  sports.set({
    back: () => calls.push("sports:back"),
    games: [
      {
        id: "g1",
        title: "Lions vs Bears",
        competition: "Cup",
        active: true,
        live: true,
        followed: true,
        feedCount: 2,
        startLabel: "LIVE",
        watch: () => calls.push("watch:g1"),
        details: () => calls.push("details:g1"),
      },
      {
        id: "g2",
        title: "Hawks vs Rovers",
        competition: "Cup",
        active: false,
        live: false,
        followed: true,
        feedCount: -3,
        startLabel: "19:30",
        watch: () => calls.push("watch:g2"),
        details: () => calls.push("details:g2"),
      },
      {
        id: "g3",
        title: "Unfollowed Derby",
        competition: "Cup",
        active: false,
        live: false,
        followed: false,
        feedCount: 1,
        startLabel: "20:00",
        watch: () => calls.push("watch:g3"),
        details: () => calls.push("details:g3"),
      },
    ],
  });

  // Default: strictly upcoming followed games only.
  const sec = upcomingOnly.upcomingGames();
  expect(sec.state).toBe("ready");
  expect(sec.items.map((g) => g.id)).toEqual(["g2"]);
  expect(sec.items[0]!.followed).toBe(true);
  expect(sec.items[0]!.status).toBe("upcoming");
  expect(sec.items[0]!.feedCount).toBe(0); // sanitized negative count
  sec.items[0]!.primary?.();
  sec.back?.();
  expect(calls).toEqual(["details:g2", "sports:back"]);

  // includeLiveFollowed: includes live followed game with watch as primary, still excludes unfollowed g3.
  const liveSec = withLive.upcomingGames();
  expect(liveSec.items.map((g) => g.id)).toEqual(["g1", "g2"]);
  expect(liveSec.items[0]!.status).toBe("live");
  liveSec.items[0]!.primary?.();
  expect(calls).toEqual(["details:g2", "sports:back", "watch:g1"]);
});

test("offer retirement rejects saved commands across frame update, synchronous A->B->A flicker, and cover", () => {
  const calls: string[] = [];
  // Intentionally reuse the exact same function reference across frames to verify guard retirement.
  const sharedAction = () => calls.push("fired");
  const frameA: HomeSportsFrame = {
    games: [
      {
        id: "g1",
        title: "Hawks vs Rovers",
        competition: "Cup",
        active: false,
        live: false,
        followed: true,
        feedCount: 1,
        startLabel: "19:30",
        details: sharedAction,
      },
    ],
  };
  const frameB: HomeSportsFrame = { games: [] };
  const sports = signal<HomeSportsFrame>(frameA);
  const covered = signal(false);

  const home = createHome({
    sports: () => sports(),
    covered: () => covered(),
  });

  const savedA = home.upcomingGames().items[0]!.primary!;
  const keyA = home.upcomingGames().offerKey;

  // Synchronous A -> B -> A flicker within one turn must retire savedA even though frameA is back.
  sports.set(frameB);
  sports.set(frameA);
  savedA();
  expect(calls).toEqual([]);
  expect(home.upcomingGames().offerKey).toBeGreaterThan(keyA);

  // Fresh handle after flicker works.
  const fresh = home.upcomingGames().items[0]!.primary!;
  fresh();
  expect(calls).toEqual(["fired"]);

  // Cover immediately retires all sections and saved commands.
  const preCoverKey = home.upcomingGames().offerKey;
  covered.set(true);
  expect(home.covered()).toBe(true);
  expect(home.upcomingGames().state).toBe("covered");
  expect(home.upcomingGames().items).toEqual([]);
  fresh();
  expect(calls).toEqual(["fired"]);

  // Uncover issues strictly higher offerKey and working fresh commands.
  covered.set(false);
  expect(home.upcomingGames().state).toBe("ready");
  expect(home.upcomingGames().offerKey).toBeGreaterThan(preCoverKey);
  home.upcomingGames().items[0]!.primary?.();
  expect(calls).toEqual(["fired", "fired"]);
});

test("limit option clamps items cleanly across invalid values", () => {
  const sports = signal<HomeSportsFrame>({
    games: Array.from({ length: 20 }, (_, i) => ({
      id: "g" + i,
      title: "Match " + i,
      competition: "League",
      active: false,
      live: false,
      followed: true,
      feedCount: 1,
      startLabel: "20:00",
    })),
  });
  expect(createHome({ sports: () => sports() }).upcomingGames().items.length).toBe(12);
  expect(createHome({ sports: () => sports() }, { limit: 3 }).upcomingGames().items.length).toBe(3);
  expect(createHome({ sports: () => sports() }, { limit: 0 }).upcomingGames().items.length).toBe(1);
  expect(createHome({ sports: () => sports() }, { limit: Number.NaN }).upcomingGames().items.length).toBe(12);
});

test("mounted UI renders all three sections, updates reactively, and drops stale held presses (with negative control)", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("id:home-root");

  expect(app.texts()).toContain("recent:ready:3");
  expect(app.texts()).toContain("favorites:ready:3");
  expect(app.texts()).toContain("games:ready:1");

  // Live taps fire authorized commands.
  await app.press("id:recent-1");
  expect(app.texts()).toContain("log:resume:northwind@0");
  await app.press("id:fav-0");
  expect(app.texts()).toContain("log:dest:jazz@0");
  await app.press("id:game-0");
  expect(app.texts()).toContain("log:game:hawks-details@0");

  // Switching Guide off Favorites leaves Destination + focused favorite and exposes Favorites open action.
  await app.press("id:fav-off");
  expect(app.count("id:fav-open")).toBe(1);
  await app.press("id:fav-open");
  expect(app.texts()).toContain("log:open-favorites@0");

  // Withdrawing sports transitions upcomingGames to unavailable.
  await app.press("id:sports-off");
  expect(app.texts()).toContain("games:unavailable:0");
  await app.press("id:sports-on");
  expect(app.texts()).toContain("games:ready:1");

  // Cover clears all sections and unmounts interactive targets; uncover restores fresh offers.
  await app.press("id:cover-on");
  expect(app.texts()).toContain("recent:covered:0");
  expect(app.texts()).toContain("favorites:covered:0");
  expect(app.texts()).toContain("games:covered:0");
  expect(app.count("id:game-0")).toBe(0);
  await app.press("id:cover-off");
  expect(app.count("id:game-0")).toBe(1);

  // Safe mode: held press across republish MUST be dropped.
  await app.press("id:safe-on");
  await app.press("id:arm-republish");
  await app.touch([{ id: 1, actions: [{ type: "down", target: "id:game-0" }] }]);
  await app.waitFor("text:rev:1");
  await app.touch([{ id: 1, actions: [{ type: "up" }] }]);
  expect(app.texts()).toContain("log:idle");

  // Negative control (unsafe mode): held press across republish FIRES the newer offer.
  await app.press("id:unsafe-on");
  await app.press("id:arm-republish");
  await app.touch([{ id: 2, actions: [{ type: "down", target: "id:game-0" }] }]);
  await app.waitFor("text:rev:2");
  await app.touch([{ id: 2, actions: [{ type: "up" }] }]);
  expect(app.texts()).toContain("log:game:hawks-details@2");
});
