// The smallest guide with the video behind it. test.sh uses it to check that
// Sports still shows the video inside its own preview.
import { Text, View } from "nsh";
import type { Command, Guide, Views } from "./ViewSDK";

export const api = 5;
export const guideLayout = "backdrop";

function button(id: string, label: string, run?: Command) {
  return (
    <View testID={id} accessible role="button" accessibilityLabel={label} onPress={run} style={{ height: 40 }}>
      <Text style={{ color: "#FFFFFF" }}>{label}</Text>
    </View>
  );
}

function guide(f: Guide) {
  return (
    <View testID="backdrop-guide" style={{ flex: 1 }}>
      {f.rows.map((row, i) => button("backdrop-guide-" + i, row.channel + " " + row.title, row.select))}
      {f.navigation?.map((item, i) => button("backdrop-nav-" + i, item.label, item.run))}
    </View>
  );
}

export const views = { guide } satisfies Views;
