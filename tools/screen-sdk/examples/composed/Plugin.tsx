import { computed, Scroll, Text, View } from "nsh";
import {
  createExperiences,
  createTheme,
  defineExperience,
  OfferButton,
  type OfferedComponent,
  type OfferedDestination,
  type Command,
  type ExperienceContext,
  type Guide,
  type Services,
  type Theme,
} from "patina-sdk";

export const api = 5;
// The host grants catalog access separately with --share-catalog.
export const catalogServices = ["channels", "tune"] as const;
export const guideLayout = "backdrop";

type Manual = {
  label: string;
  choose?: Command;
  rows: { channel: string; title: string; nextTitle: string; select?: Command }[];
};
type Grants = Pick<Services, "channels"> & { manual: () => Manual };
const { component, destination, experience } = defineExperience<Grants>();
const line = { numberOfLines: 1, textOverflow: "ellipsis" } as const;

function button(theme: () => Theme, id: string, label: string, run?: Command) {
  if (!run) return null;
  return (
    <View
      style={{
        height: theme().target,
        minWidth: theme().target,
        maxWidth: 240,
        borderRadius: theme().radius,
        backgroundColor: theme().accent,
      }}
    >
      <OfferButton testID={id} label={() => label} command={() => run}>
        <View style={{ flex: 1, paddingHorizontal: theme().gap, justifyContent: "center" }}>
          <Text
            style={{
              ...line,
              color: theme().onAccent,
              fontSize: theme().bodySize,
              textAlign: "center",
              fontWeight: "700",
            }}
          >
            {label}
          </Text>
        </View>
      </OfferButton>
    </View>
  );
}

// The catalog owns group membership, paging and playback permission.
export function newsParts(theme: () => Theme) {
  function news(ctx: ExperienceContext<Grants>, strip: boolean) {
    return (
      <View testID={strip ? "news-strip" : "news-page"} style={{ gap: theme().gap }}>
        {() => {
          const page = ctx.use("channels")?.();
          const manual = page ? undefined : ctx.use("manual")?.();
          const heading = page?.group || (manual ? manual.label || "Current guide" : "Choose a group");
          const action = (id: string, label: string, run?: Command) => button(theme, id, label, run);
          const items = page
            ? page.rows.map((row, i) => ({ row, control: action("watch-" + i, "Watch", row.tune) }))
            : (manual?.rows.map((row, i) => ({ row, control: action("select-" + i, "Select", row.select) })) ?? []);
          const cards = items.map(({ row, control }, i) => (
            <View
              testID={"channel-" + i}
              style={{
                width: strip ? 254 : "100%",
                padding: theme().gap,
                gap: theme().gap,
                backgroundColor: theme().surface,
                borderRadius: theme().radius,
              }}
            >
              <Text style={{ ...line, fontWeight: "700", fontSize: theme().bodySize, color: theme().text }}>
                {row.channel || "Unnamed channel"}
              </Text>
              <Text style={{ ...line, color: theme().text, fontSize: theme().bodySize }}>
                {row.title || "Schedule unavailable"}
              </Text>
              {row.nextTitle ? (
                <Text style={{ ...line, color: theme().muted, fontSize: theme().bodySize }}>
                  {"Next · " + row.nextTitle}
                </Text>
              ) : null}
              {control}
            </View>
          ));
          return (
            <View style={{ gap: theme().gap }}>
              <Text style={{ ...line, color: theme().text, fontSize: theme().titleSize, fontWeight: "700" }}>
                {strip ? "News" : heading}
              </Text>
              {strip ? (
                <Text style={{ ...line, color: theme().muted, fontSize: theme().bodySize }}>{heading}</Text>
              ) : null}
              <Scroll
                horizontal
                style={{ height: theme().target, flexShrink: 0 }}
                contentStyle={{ gap: theme().gap }}
              >
                {action("groups", "Choose group", page?.back ?? manual?.choose)}
                {page?.groups.map((group, i) => action("group-" + i, group.label, group.open))}
                {action("previous", "Previous", page?.previous)}
                {action("next", "Next", page?.next)}
              </Scroll>
              {cards.length ? (
                strip ? (
                  <Scroll horizontal contentStyle={{ gap: theme().gap }}>
                    {cards}
                  </Scroll>
                ) : (
                  cards
                )
              ) : !page?.groups.length ? (
                <Text style={{ color: theme().muted, fontSize: theme().bodySize }}>No channels available</Text>
              ) : null}
            </View>
          );
        }}
      </View>
    );
  }

  const shared = { schema: 1, title: "News", capabilities: ["channels", "manual"] } as const;
  return {
    page: experience({
      ...shared,
      id: "news-page",
      destinations: [
        destination({
          id: "news",
          title: shared.title,
          wants: shared.capabilities,
          render: (ctx) => news(ctx, false),
        }),
      ],
    }),
    strip: experience({
      ...shared,
      id: "news-strip",
      components: [
        component({ id: "headlines", slot: "home", wants: shared.capabilities, render: (ctx) => news(ctx, true) }),
      ],
    }),
  };
}

export function createComposition(read: () => Guide) {
  const theme = createTheme(() => read().theme);
  const parts = newsParts(theme);
  const shell = createExperiences<Grants>({
    maxDestinations: 1,
    capabilities: ["channels", "manual"],
    grants: () => {
      const f = read();
      if (f.covered || f.columnsOpen) return;
      return {
        channels: f.services?.channels,
        manual: () => ({
          label: f.groups.label,
          choose: f.groups.run,
          rows: f.rows.map(({ channel, title, next, select }) => ({ channel, title, nextTitle: next.title, select })),
        }),
      };
    },
  });
  const page = computed(() => !!read().timeline);
  const mode = computed(() => (read().covered ? "covered" : read().columnsOpen ? "drawer" : "open"));
  // The host offers one page in addition to Home.
  const dest = computed(() => shell.destinations()[0]);
  const entries = computed((): readonly (OfferedComponent | OfferedDestination)[] =>
    page() ? shell.destinations() : shell.components("home"),
  );
  const playing = computed(() => read().rows.find((row) => row.playing)?.channel);
  function render() {
    return (
      <View testID="composed" style={{ flex: 1, minHeight: 0, backgroundColor: theme().background }}>
        {() => {
          if (mode() === "covered") return null;
          if (mode() === "drawer")
            return (
              <View style={{ marginLeft: read().columnsWidth }}>
                {() => button(theme, "close", "Close", read().closeColumns)}
              </View>
            );
          return (
            <Scroll contentStyle={{ padding: theme().inset, gap: theme().gap }}>
              <View style={{ flexDirection: "row", alignItems: "center", gap: theme().gap }}>
                <Text
                  role="header"
                  style={{ ...line, flex: 1, color: theme().text, fontWeight: "800", fontSize: theme().titleSize }}
                >
                  {page() ? dest()?.title || "Guide" : "Home"}
                </Text>
                {() =>
                  page()
                    ? button(theme, "home", "Home", read().home ?? read().switchPage)
                    : dest()
                      ? button(theme, "open", dest()!.title, read().switchPage)
                      : null
                }
              </View>
              {() =>
                playing() ? (
                  <Text style={{ ...line, color: theme().muted, fontSize: theme().bodySize }}>
                    {"Playing · " + playing()}
                  </Text>
                ) : null
              }
              {() => (page() && !dest() ? <Text style={{ color: theme().muted }}>Page unavailable</Text> : null)}
              <Each of={entries()} key={(entry) => entry}>
                {(entry) => entry().render()}
              </Each>
            </Scroll>
          );
        }}
      </View>
    );
  }
  return { render, registerPage: () => shell.register(parts.page), registerStrip: () => shell.register(parts.strip) };
}

export function mountedGuide(read: () => Guide) {
  const shell = createComposition(read);
  if (!shell.registerPage().ok || !shell.registerStrip().ok) return null;
  return shell.render();
}

export const views = { guide: (frame: Guide) => mountedGuide(() => frame) };
