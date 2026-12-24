// A stand-in for the native rail. App.tsx and Native.tsx draw its pages in different ways.
import { signal, Text, View, type JSX } from "nsh";
import { createNavigation, type Navigation, type Page, type PageStack } from "./patina-sdk/navigation";

export type Draw = {
  stack?: PageStack<string>;
  /** Answers in a later turn, as native code does. Otherwise at once. */
  later?: boolean;
  render: (pages: () => readonly Page<string>[], page: (page: Page<string>) => JSX.Element) => JSX.Element;
};

export function Host(props: Draw) {
  const scope = signal<string | undefined>("w0/m1/v1");
  const installed = signal(["songs", "albums", "lyrics"]);
  const ticket = signal(0);
  const refuse = signal(false);
  const shown = signal(true);
  const order = signal(["a", "b"]);
  const twin = signal(false);
  const drawn = signal(0);
  const log = signal("");
  const focused = signal("");
  const holding = signal(false);
  let issued = 0;
  let answers: (() => void)[] = [];
  const answer = () => { const now = answers; answers = []; now.forEach((run) => run()); };
  const native = (run: () => void) => {
    if (!props.later && !holding()) return run();
    answers.push(run);
    if (!holding()) setTimeout(answer, 0);
  };
  let nav: Navigation<string>;
  const kept: Page<string>[] = [];
  const say = (text: string) => log.set(log() + text + ";");
  const button = (id: string, press: () => void) => (
    <View testID={id} accessible role="button" accessibilityLabel={id} onPress={press}><Text>{id}</Text></View>
  );

  function Pages() {
    nav = createNavigation<string>({
      scope,
      allowed: (route) => installed().includes(route),
      ticket,
      // Like the native rail, accept nothing while covered.
      open: () => {
        const wanted = ++issued, asked = scope();
        native(() => ticket.set(refuse() || !asked || scope() !== asked ? 0 : wanted));
        return wanted;
      },
      close: (old) => { say("close " + old); native(() => { if (ticket() === old) ticket.set(0); }); },
    }, props.stack);
    return (
      props.render(nav.pages, (page) => {
          if (!kept.includes(page)) kept.push(page);
          const typed = signal(0);
          return (
            <View>
              <Text>{page.route} {() => (page.live() ? "live" : "idle")} {() => typed()}</Text>
              {button(page.route + "-count", () => typed.set(typed() + 1))}
              {button(page.route + "-albums", () => page.push("albums"))}
              {button(page.route + "-lyrics", () => page.push("lyrics"))}
              {button(page.route + "-missing", () => say("missing " + page.push("missing")))}
              {button(page.route + "-swap", () => page.replace("lyrics"))}
              {button(page.route + "-back", () => page.back())}
              {() => {
                drawn();
                return order().map((key) => { const spot = page.focusable(key); return (
                  <View testID={page.route + "-" + key} accessible role="button" accessibilityLabel={key}
                    ref={spot.ref}
                    onFocus={() => { spot.onFocus(); focused.set(page.route + "-" + key); }}
                    onBlur={() => focused.set("")}
                    onPress={() => { say("pressed " + page.route + "-" + key); if (key === "b") page.push("albums"); }}><Text>{key}</Text></View>
                ); });
              }}
              {() => {
                if (!twin()) return null;
                const spot = page.focusable("b");
                return (
                  <View testID={page.route + "-moved"} accessible role="button" accessibilityLabel="moved" ref={spot.ref}
                    onFocus={() => focused.set(page.route + "-moved")} onPress={() => {}}><Text>moved</Text></View>
                );
              }}
            </View>
          );
      })
    );
  }
  const stale = (run: (page: Page<string>) => void) => () => kept.slice(0, -1).forEach(run);
  return (
    <View style={{ flex: 1 }}>
      <Text testID="state">
        {() => `pages=${shown() && nav ? nav.pages().map((p) => p.route).join(",") : ""} ticket=${ticket()}`}
      </Text>
      <Text>focus={() => focused()}</Text>
      <Text testID="log">log={() => log()}</Text>
      {() => (shown() ? <Pages /> : null)}
      {button("open-songs", () => say("open " + nav.open("songs")))}
      {button("open-albums", () => say("open " + nav.open("albums")))}
      {button("native-back", () => ticket.set(0))}
      {button("cover", () => { scope.set(undefined); ticket.set(0); })}
      {button("uncover", () => scope.set("w0/m1/v1"))}
      {button("remount", () => scope.set("w0/m2/v1"))}
      {button("other-owner", () => ticket.set(900))}
      {button("hold", () => holding.set(true))}
      {button("answer", () => { holding.set(false); answer(); })}
      {button("refuse", () => refuse.set(true))}
      {button("withdraw-albums", () => installed.set(["songs", "lyrics"]))}
      {button("withdraw-songs", () => installed.set(["albums", "lyrics"]))}
      {button("withdraw-all", () => installed.set([]))}
      {button("stale-commands", stale((page) => { page.push("lyrics"); page.replace("lyrics"); page.back(); }))}
      {button("dispose", () => shown.set(false))}
      {button("all-commands", () => { kept.forEach((page) => { page.push("lyrics"); page.back(); }); nav.open("songs"); nav.closeAll(); })}
      {button("reorder", () => order.set(["b", "a"]))}
      {button("redraw", () => drawn.set(drawn() + 1))}
      {button("move-b", () => { twin.set(true); order.set(["a"]); })}
      {button("drop-b", () => order.set(["a"]))}
    </View>
  );
}
