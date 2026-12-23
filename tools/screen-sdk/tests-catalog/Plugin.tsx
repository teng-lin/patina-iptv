import { effect, Text, View } from "nsh";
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
  // The desktop opens the Guide columns during startup. Let the host
  // dismiss them before checking the catalog, just as a viewer would.
  effect(() => {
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
