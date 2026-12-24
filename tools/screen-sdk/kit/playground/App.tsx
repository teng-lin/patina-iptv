import { mount, signal, Scroll, Text, View } from "nsh";
import type { GuideOptions, Views } from "patina-sdk";
import * as entry from "./Plugin";
import { createLab } from "./model";

type Plugin = GuideOptions & {
  api: 5;
  views: Views;
};

const plugin: Plugin = entry;

function Playground() {
  const revision = signal(0);
  let generation = 0;
  const lab = createLab(() => revision.set(++generation));

  const read = () => {
    revision();
    return lab.read();
  };

  const dimensions = () => {
    revision();
    return lab.dimensions();
  };

  const status = () => {
    revision();
    return lab.status();
  };

  const snapshot = plugin.views.guide;
  if (typeof snapshot !== "function") throw new Error("Expected API 5 views.guide");
  const preview = plugin.mountedGuide
    ? plugin.mountedGuide(read)
    : () => snapshot(read());

  return (
    <View
      testID="playground"
      style={{ flex: 1, backgroundColor: "#101620", padding: 12, gap: 10 }}
    >
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 6 }}>
        {lab.controls.map(control => (
          <View
            testID={"lab-" + control.id}
            accessible
            role="button"
            accessibilityLabel={control.label}
            onPress={control.run}
            style={{
              minHeight: 44,
              minWidth: 44,
              alignItems: "center",
              paddingHorizontal: 12,
              justifyContent: "center",
              backgroundColor: "#243348",
              borderRadius: 6,
            }}
          >
            <Text style={{ color: "#FFFFFF", fontSize: 14 }}>
              {control.label}
            </Text>
          </View>
        ))}
      </View>

      <Text
        testID="lab-status"
        style={{ color: "#B8D8FF", fontSize: 14 }}
      >
        {status}
      </Text>

      <Scroll style={{ flex: 1 }}>
        <Scroll horizontal style={{ height: dimensions()[1], flexShrink: 0 }}>
          <View
            testID="lab-viewport"
            style={{
              width: dimensions()[0],
              height: dimensions()[1],
              flexShrink: 0,
              overflow: "hidden",
              backgroundColor: read().theme.background,
            }}
          >
            {preview}
          </View>
        </Scroll>
      </Scroll>
    </View>
  );
}

mount(Playground);
