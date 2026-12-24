import { computed, mount, signal, Text, View } from "nsh";
import type { Browse, Control, Guide, MediaPage, Services } from "patina-sdk";
import type { HomeDestinationFrame, HomeSportsFrame } from "./patina-sdk/home";
import { createPersonalizedHome } from "./Plugin";

const control: Control = { label: "", focused: false, selected: false, destructive: false };
const nextProg = { title: "Weather", timeSpan: "21:30-22:00" };

function Preview() {
  const covered = signal(false);
  const drawer = signal(false);
  const light = signal(false);
  const sportsConnected = signal(true);
  const favSelected = signal(true);
  const receipt = signal("Idle");
  const log = (msg: string) => () => receipt.set(msg);

  const mediaPage = computed((): MediaPage => ({
    movies: {
      state: "ready",
      items: [
        { title: "Harbor Lights", year: 2025, durationSecs: 5400, resume: log("Resume Harbor Lights") },
      ],
      more: log("More Movies"),
    },
    shows: { state: "ready", items: [] },
    recordings: {
      state: "ready",
      items: [
        { title: "Evening Brief", channel: "Civic One", startUnix: 100, endUnix: 200, status: "Recorded", resume: log("Resume Evening Brief") },
      ],
    },
  }));

  const services: Services = {
    channels: () => undefined,
    media: () => mediaPage(),
  };

  const guide = computed((): Guide => ({
    kind: "guide",
    time: "21:00",
    keys: true,
    next: nextProg,
    channel: "Civic One",
    title: "Evening News",
    description: "",
    timeSpan: "21:00-21:30",
    source: "Synthetic",
    emptyMessage: "",
    emptyAction: control,
    menu: control,
    now: control,
    groups: { ...control, label: "All Channels" },
    favorites: {
      ...control,
      label: "Favorites",
      selected: favSelected(),
      run: favSelected() ? undefined : log("Open Favorites"),
    },
    state: "ready",
    covered: covered(),
    columnsOpen: drawer(),
    columnsWidth: 160,
    closeColumns: () => drawer.set(false),
    preview: { x: 0, y: 0, width: 0, height: 0, playing: true, focused: false },
    theme: light()
      ? { background: "#ffffff", text: "#101010", muted: "#454545", accent: "#003366" }
      : { background: "#101820", text: "#ffffff", muted: "#bdd3ec", accent: "#74e4c4" },
    services,
    rows: [
      {
        rowKey: "civic-1",
        channel: "Civic One",
        title: "Evening News",
        timeSpan: "21:00-21:30",
        state: "title",
        live: true,
        playing: true,
        focused: true,
        next: nextProg,
        select: log("Tune Civic One"),
      },
    ],
  }));

  const movies = computed((): Browse => ({
    kind: "movies",
    page: "browse",
    offset: 0,
    total: 1,
    columns: 3,
    hasMore: false,
    theme: guide().theme,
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
        positionSecs: 2700,
        durationSecs: 5400,
        select: log("Continue Northwind Express"),
      },
    ],
  }));

  const destination = computed((): HomeDestinationFrame => ({
    title: "Radio",
    favoritesOnly: false,
    items: [
      { title: "Metro Jazz", subtitle: "Quartet", verb: "Listen", favorite: true, activate: log("Listen Metro Jazz") },
    ],
  }));

  const sports = computed((): HomeSportsFrame | undefined =>
    sportsConnected()
      ? {
          games: [
            {
              id: "g-hawks",
              title: "Hawks vs Rovers",
              competition: "Premier Cup",
              active: false,
              live: false,
              followed: true,
              feedCount: 2,
              startLabel: "Tomorrow 19:30",
              details: log("Details Hawks vs Rovers"),
              watch: log("Watch Hawks vs Rovers"),
            },
            {
              id: "g-unfollowed",
              title: "Sharks vs Comets",
              competition: "Other League",
              active: false,
              live: false,
              followed: false,
              feedCount: 1,
              startLabel: "Tomorrow 21:00",
              details: log("Unfollowed"),
            },
          ],
        }
      : undefined,
  );

  const composition = createPersonalizedHome({ guide, movies, destination, sports });
  composition.register();

  return (
    <View style={{ flex: 1 }}>
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}>
        <View testID="toggle-cover" onPress={() => covered.set(!covered())}><Text>cover</Text></View>
        <View testID="toggle-drawer" onPress={() => drawer.set(!drawer())}><Text>drawer</Text></View>
        <View testID="toggle-theme" onPress={() => light.set(!light())}><Text>theme</Text></View>
        <View testID="toggle-sports" onPress={() => sportsConnected.set(!sportsConnected())}><Text>sports</Text></View>
        <View testID="toggle-favs" onPress={() => favSelected.set(!favSelected())}><Text>favs</Text></View>
        <Text testID="receipt">{receipt}</Text>
      </View>
      {composition.render()}
    </View>
  );
}

mount(Preview);
