// The registry joined to navigation.ts, over a synthetic native ticket.
import { mount, signal, Text, View } from "nsh";
import { createExperiences, defineExperience, type ExperienceRegistration, type OfferedDestination } from "./patina-sdk/experience";
import { createNavigation, type Navigation, type Page } from "./patina-sdk/navigation";
import { OfferButton } from "./patina-sdk/targets";

const { destination, experience } = defineExperience<{ guide: () => string }>();
const module = (id: string, needs: "guide"[] = []) => experience({
  schema: 1, id, title: id, capabilities: ["guide"],
  destinations: [destination({ id, title: id, needs, render: () => <Text>{id} page</Text> })],
});

mount(() => {
  const ticket = signal(0);
  const focused = signal("");
  const granted = signal(true);
  let issued = 0;
  // What Enter does on the focused control, so that focus moves only with the page.
  let armed: (() => void) | undefined;
  const nav: Navigation<OfferedDestination> = createNavigation<OfferedDestination>({
    scope: () => "w0/m1/v1", ticket,
    allowed: entry => entry.live(),
    open: () => { ticket.set(++issued); return issued; },
    close: old => { if (ticket() === old) ticket.set(0); },
  });
  const shell = createExperiences<{ guide: () => string }>({
    capabilities: ["guide"], grants: () => granted() ? { guide: () => "Morning" } : {},
    open: entry => { nav.open(entry); },
  });
  const holds: Record<string, ExperienceRegistration> = {};
  const keep = (r: ReturnType<typeof shell.register>) => { if (r.ok) holds[r.value.id] = r.value; };
  keep(shell.register(module("news")));
  keep(shell.register(module("songs", ["guide"])));
  const button = (id: string, press: () => void) =>
    <View testID={id} accessible role="button" accessibilityLabel={id} focusable={false} style={{ height: 24 }} onPress={press} />;
  const draw = (page: Page<OfferedDestination>) => {
    const id = page.route.id;
    const spot = page.focusable("play");
    return <View>
      {page.route.render()}
      <View testID={id + "-play"} focusable accessible role="button" accessibilityLabel="Play" ref={spot.ref}
        onFocus={() => { spot.onFocus(); focused.set(id); }} onBlur={() => focused.set("")} style={{ height: 24 }} onPress={() => armed?.()} />
    </View>;
  };
  return <View style={{ flex: 1 }}>
    <Text>{() => "pages=" + nav.pages().map(p => p.route.id).join(",") + " focus=" + focused()}</Text>
    <Each of={shell.destinations()} key={entry => entry}>{entry => <View style={{ height: 24 }}>
      <OfferButton testID={"open-" + entry().id} command={() => entry().open} label={() => entry().title} /></View>}</Each>
    {button("replace-news", () => keep(holds.news.replace(module("news"))))}
    {button("arm-other", () => { armed = () => keep(shell.register(module("other"))); })}
    {button("arm-songs", () => { armed = () => { nav.pages().at(-1)!.push(shell.destination("songs")!); }; })}
    {button("withdraw", () => granted.set(false))}
    {button("grant", () => granted.set(true))}
    <View style={{ height: 300 }}>
      <Each of={nav.pages()} key={page => page}>{(page, index) => {
        const covered = () => index() !== nav.pages().length - 1;
        return <View accessibilityElementsHidden={covered()}
          style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0, visibility: covered() ? "hidden" : "visible" }}>{draw(page())}</View>;
      }}</Each>
    </View>
  </View>;
});
