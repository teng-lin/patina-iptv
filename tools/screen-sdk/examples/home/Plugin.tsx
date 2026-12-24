import { computed, Scroll, Text, View } from "nsh";
import {
  createExperiences,
  createTheme,
  defineExperience,
  OfferButton,
  type Browse,
  type Command,
  type Detail,
  type ExperienceContext,
  type Guide,
  type Recordings,
  type Theme,
} from "patina-sdk";
import {
  createHome,
  type HomeDestinationFrame,
  type HomeSources,
  type HomeSportsFrame,
} from "./patina-sdk/home";

export const api = 5;
// Uses only existing authorized services when the host grants them. No new permissions.
export const catalogServices = ["channels", "media", "tune", "resume"] as const;
export const guideLayout = "backdrop";

export type PersonalizedHomeInputs = Readonly<{
  guide: () => Guide;
  movies?: () => Browse | Detail | undefined;
  shows?: () => Browse | Detail | undefined;
  recordings?: () => Recordings | undefined;
  destination?: () => HomeDestinationFrame | undefined;
  sports?: () => HomeSportsFrame | undefined;
}>;

type Grants = Readonly<{
  home: () => ReturnType<typeof createHome>;
}>;

const { component, experience } = defineExperience<Grants>();
const line = { numberOfLines: 1, textOverflow: "ellipsis" } as const;

function actionButton(theme: () => Theme, id: string, label: string, run?: Command) {
  if (!run) return null;
  return (
    <View
      style={{
        height: theme().target,
        minWidth: theme().target,
        maxWidth: 220,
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

function sectionHeader(theme: () => Theme, title: string, state: string, action?: ReturnType<typeof actionButton>) {
  return (
    <View style={{ flexDirection: "row", alignItems: "center", gap: theme().gap }}>
      <Text
        role="header"
        style={{ ...line, flex: 1, color: theme().text, fontSize: theme().titleSize, fontWeight: "700" }}
      >
        {title}
      </Text>
      <Text style={{ ...line, color: theme().muted, fontSize: theme().bodySize }}>{state}</Text>
      {action}
    </View>
  );
}

function formatProgress(progress?: number, remainingSecs?: number): string {
  if (progress === undefined) return "";
  const pct = Math.round(progress * 100);
  if (remainingSecs === undefined) return pct + "%";
  const mins = Math.max(1, Math.round(remainingSecs / 60));
  return `${pct}% · ${mins}m left`;
}

export function homeParts(theme: () => Theme) {
  function renderSection(ctx: ExperienceContext<Grants>, kind: "recent" | "favorites" | "upcomingGames") {
    return (
      <View testID={"section-" + kind} style={{ gap: theme().gap }}>
        {() => {
          const home = ctx.use("home")?.();
          if (!home) return null;

          if (kind === "recent") {
            const sec = home.recent();
            return (
              <View style={{ gap: theme().gap }}>
                {sectionHeader(
                  theme,
                  sec.title,
                  sec.state,
                  actionButton(theme, "recent-more", "More", sec.more) ??
                    actionButton(theme, "recent-retry", "Retry", sec.retry),
                )}
                {sec.items.length ? (
                  <Scroll horizontal contentStyle={{ gap: theme().gap }}>
                    {sec.items.map((item, i) => (
                      <View
                        testID={"recent-card-" + i}
                        style={{
                          width: 240,
                          padding: theme().gap,
                          gap: 6,
                          backgroundColor: theme().surface,
                          borderRadius: theme().radius,
                        }}
                      >
                        <Text style={{ ...line, color: theme().text, fontSize: theme().bodySize, fontWeight: "700" }}>
                          {item.title}
                        </Text>
                        <Text style={{ ...line, color: theme().muted, fontSize: theme().bodySize }}>
                          {item.subtitle || item.badge}
                        </Text>
                        {item.progress !== undefined ? (
                          <Text style={{ ...line, color: theme().accent, fontSize: theme().bodySize }}>
                            {formatProgress(item.progress, item.remainingSecs)}
                          </Text>
                        ) : null}
                        {actionButton(theme, "recent-open-" + i, item.badge || "Continue", item.primary)}
                      </View>
                    ))}
                  </Scroll>
                ) : (
                  <Text style={{ color: theme().muted, fontSize: theme().bodySize }}>
                    {sec.state === "loading" ? "Loading recent titles…" : "Nothing to continue right now"}
                  </Text>
                )}
              </View>
            );
          }

          if (kind === "favorites") {
            const sec = home.favorites();
            return (
              <View style={{ gap: theme().gap }}>
                {sectionHeader(
                  theme,
                  sec.title,
                  sec.state,
                  actionButton(theme, "favorites-open", sec.openLabel || "Favorites", sec.open),
                )}
                {sec.items.length ? (
                  <Scroll horizontal contentStyle={{ gap: theme().gap }}>
                    {sec.items.map((item, i) => (
                      <View
                        testID={"fav-card-" + i}
                        style={{
                          width: 240,
                          padding: theme().gap,
                          gap: 6,
                          backgroundColor: theme().surface,
                          borderRadius: theme().radius,
                        }}
                      >
                        <Text style={{ ...line, color: theme().text, fontSize: theme().bodySize, fontWeight: "700" }}>
                          {item.title}
                        </Text>
                        <Text style={{ ...line, color: theme().muted, fontSize: theme().bodySize }}>
                          {item.subtitle || item.meta || "Favorite"}
                        </Text>
                        {actionButton(theme, "fav-open-" + i, item.kind === "destination" ? item.meta || "Open" : "Watch", item.primary)}
                      </View>
                    ))}
                  </Scroll>
                ) : (
                  <Text style={{ color: theme().muted, fontSize: theme().bodySize }}>
                    No favorites visible in the current list
                  </Text>
                )}
              </View>
            );
          }

          const sec = home.upcomingGames();
          return (
            <View style={{ gap: theme().gap }}>
              {sectionHeader(theme, sec.title, sec.state)}
              {sec.items.length ? (
                <Scroll horizontal contentStyle={{ gap: theme().gap }}>
                  {sec.items.map((game, i) => (
                    <View
                      testID={"game-card-" + i}
                      style={{
                        width: 256,
                        padding: theme().gap,
                        gap: 6,
                        backgroundColor: theme().surface,
                        borderRadius: theme().radius,
                      }}
                    >
                      <Text style={{ ...line, color: theme().text, fontSize: theme().bodySize, fontWeight: "700" }}>
                        {game.title}
                      </Text>
                      <Text style={{ ...line, color: theme().muted, fontSize: theme().bodySize }}>
                        {`${game.competition} · ${game.startLabel}`}
                      </Text>
                      {actionButton(
                        theme,
                        "game-open-" + i,
                        game.live ? "Watch Live" : "Game Details",
                        game.primary,
                      )}
                    </View>
                  ))}
                </Scroll>
              ) : (
                <Text style={{ color: theme().muted, fontSize: theme().bodySize }}>
                  {sec.state === "unavailable" ? "Sports feed not connected" : "No upcoming followed games"}
                </Text>
              )}
            </View>
          );
        }}
      </View>
    );
  }

  return experience({
    schema: 1,
    id: "personalized-home",
    title: "Personalized Home",
    capabilities: ["home"],
    components: [
      component({ id: "continue-watching", slot: "home", needs: ["home"], render: (ctx) => renderSection(ctx, "recent") }),
      component({ id: "favorites-strip", slot: "home", needs: ["home"], render: (ctx) => renderSection(ctx, "favorites") }),
      component({ id: "upcoming-games", slot: "home", needs: ["home"], render: (ctx) => renderSection(ctx, "upcomingGames") }),
    ],
  });
}

export function createPersonalizedHome(inputs: PersonalizedHomeInputs) {
  const theme = createTheme(() => inputs.guide().theme);
  const sources: HomeSources = {
    guide: inputs.guide,
    movies: inputs.movies,
    shows: inputs.shows,
    recordings: inputs.recordings,
    destination: inputs.destination,
    sports: inputs.sports,
    covered: () => inputs.guide().covered || inputs.guide().columnsOpen,
  };
  const home = createHome(sources);
  const manifest = homeParts(theme);

  const shell = createExperiences<Grants>({
    maxDestinations: 0,
    capabilities: ["home"],
    grants: () => {
      const f = inputs.guide();
      if (f.covered || f.columnsOpen) return;
      return { home: () => home };
    },
  });

  const mode = computed(() =>
    inputs.guide().covered ? "covered" : inputs.guide().columnsOpen ? "drawer" : "open",
  );
  const strips = computed(() => shell.components("home"));

  function render() {
    return (
      <View testID="personalized-home" style={{ flex: 1, minHeight: 0, backgroundColor: theme().background }}>
        {() => {
          if (mode() === "covered") return null;
          if (mode() === "drawer") {
            return (
              <View style={{ marginLeft: inputs.guide().columnsWidth }}>
                {() => actionButton(theme, "close-drawer", "Close", inputs.guide().closeColumns)}
              </View>
            );
          }
          return (
            <Scroll contentStyle={{ padding: theme().inset, gap: theme().gap }}>
              <Text
                role="header"
                style={{ ...line, color: theme().text, fontWeight: "800", fontSize: theme().titleSize }}
              >
                Home
              </Text>
              <Each of={strips()} key={(entry) => entry}>
                {(entry) => entry().render()}
              </Each>
            </Scroll>
          );
        }}
      </View>
    );
  }

  return {
    home,
    render,
    register: () => shell.register(manifest),
  };
}

export function mountedGuide(read: () => Guide) {
  const composition = createPersonalizedHome({ guide: read });
  if (!composition.register().ok) return null;
  return composition.render();
}

export const views = { guide: (frame: Guide) => mountedGuide(() => frame) };
