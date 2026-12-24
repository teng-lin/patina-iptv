import { effect, signal, Text, View } from "nsh";
import type { Guide } from "./ViewSDK";

export const api = 5;
export const catalogServices = ["channels", "tune"] as const;
export const views = { guide: () => <Text>Missing mounted guide</Text> };

function button(id: string, run?: () => void) {
  return run ? (
    <View testID={"catalog-" + id} accessible role="button" accessibilityLabel={id}
      style={{ height: 44 }} onPress={run}><Text>{id}</Text></View>
  ) : null;
}

export function mountedGuide(read: () => Guide) {
  // Rust presses Start after the full stored schedule has been adopted.
  // Until then, leave the columns alone and never mount catalog-page.
  const started = signal(false);
  effect(() => {
    if (!started()) return;
    const guide = read();
    if (guide.state === "ready" && guide.columnsOpen && !guide.covered && guide.closeColumns)
      queueMicrotask(guide.closeColumns);
  });
  return (
    <View style={{ flex: 1, padding: 32 }}>
      <View testID="catalog-guide-0">
        <Text>{() => read().channel + " / " + read().groups.label}</Text>
      </View>
      {() => {
        if (!started()) return (
          <View style={{ alignSelf: "flex-end", width: 160 }}>
            {button("start", () => started.set(true))}
          </View>
        );
        const page = read().services?.channels();
        if (!page) return <Text>Catalog unavailable</Text>;
        const { group, groups, rows, next, previous, back } = page;
        const summary = group
          ? [group, rows.length, rows[0]?.channel, rows.at(-1)?.channel,
              previous && "previous", next && "next"].filter(Boolean).join(" ")
          : groups.map(item => item.label).sort().join(" ");
        return (
          <View>
            <View testID="catalog-page"><Text>{summary}</Text></View>
            {button("sport", groups.find(item => item.label === "Sport")?.open)}
            {button("next", next)}
            {button("previous", previous)}
            {button("back", back)}
          </View>
        );
      }}
    </View>
  );
}
