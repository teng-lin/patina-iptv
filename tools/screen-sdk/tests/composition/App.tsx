// A synthetic host for Sample.tsx. It issues tickets as the native shell does.
import { mount, signal, Text, View } from "nsh";
import type { ExperienceRegistration, OfferedDestination } from "patina-sdk";
import { createSampleShell, looks, schedule, type Palette } from "./Sample";

const dark: Palette = { background: "#101820", text: "#ffffff", muted: "#bdd3ec", accent: "#74e4c4" };
const light: Palette = { background: "#ffffff", text: "#101010", muted: "#454545", accent: "#003366" };

mount(() => {
  const scope = signal<string | undefined>("w0/m1/v1");
  const ticket = signal(0);
  const denied = signal<readonly string[]>([]);
  const refuse = signal(false);
  const palette = signal(dark);
  const programme = signal("Garden Hour");
  const sharing = signal(true);
  const log = signal("");
  let issued = 0;
  const say = (text: string) => log.set(log() + text + ";");
  const now = () => programme();
  const sample = createSampleShell({
    palette,
    now: () => sharing() ? now : undefined,
    navigation: {
      scope, ticket,
      allowed: route => !denied().includes(route.id),
      open: () => {
        if (refuse()) return 0;
        ticket.set(++issued);
        return issued;
      },
      close: old => { if (ticket() === old) ticket.set(0); },
    },
  });
  const { shell, nav } = sample;
  const holds: Record<string, ExperienceRegistration> = {};
  const add = (...manifests: ReturnType<typeof schedule>[]) => {
    const result = shell.change({ add: manifests });
    if (result.ok) for (const hold of result.value) holds[hold.id] = hold;
    return result.ok ? "ok" : result.issues.map(issue => issue.code + " " + issue.path).join(",");
  };
  say("start " + add(schedule(), looks()));
  let saved: OfferedDestination | undefined;
  const replace = () => {
    const result = holds.schedule.replace(schedule());
    if (result.ok) holds.schedule = result.value;
  };
  // An honest mistake: the shape is right but nobody could read it.
  const faint = () => ({ schema: 1, id: "faint", title: "Faint", themes: [{ id: "faint", title: "Faint", options: {
    mode: "replace", tokens: { ...looks().themes![1]!.options.tokens, text: "#eeeeee" } } }] }) as const;
  const controls: Record<string, () => void> = {
    "native-back": () => ticket.set(0),
    cover: () => { scope.set(undefined); ticket.set(0); },
    uncover: () => scope.set("w0/m1/v1"),
    remount: () => scope.set("w0/m2/v1"),
    "other-owner": () => ticket.set(900),
    refuse: () => refuse.set(true),
    "deny-now": () => denied.set(["now"]),
    "deny-later": () => denied.set(["later"]),
    light: () => palette.set(light),
    programme: () => programme.set("Studio News"),
    unshare: () => sharing.set(false),
    share: () => sharing.set(true),
    save: () => { saved = shell.destination("now"); },
    "open-saved": () => saved!.open(),
    offer: () => say("offer " + !!sample.show("now")),
    replace,
    "replace-later": () => { setTimeout(replace, 300); },
    "light-later": () => { setTimeout(() => palette.set(light), 300); },
    "remove-schedule": () => say("remove " + holds.schedule.unregister()),
    "remove-looks": () => say("remove " + holds.looks.unregister()),
    "add-looks": () => say("looks " + add(looks())),
    "add-faint": () => say("faint " + add(faint())),
    "add-both": () => say("both " + add(faint(), schedule())),
  };
  return <View style={{ flex: 1 }}>
    <Text>{() => `pages=${nav.pages().map(page => page.route.id).join(",")} ticket=${ticket()}`}</Text>
    <Text>{() => "log=" + log()}</Text>
    <View style={{ flexDirection: "row", flexWrap: "wrap" }}>
      {Object.entries(controls).map(([id, press]) =>
        <View testID={id} accessible role="button" accessibilityLabel={id} focusable={false}
          style={{ width: 40, height: 24 }} onPress={press} />)}
    </View>
    {sample.render()}
  </View>;
});
