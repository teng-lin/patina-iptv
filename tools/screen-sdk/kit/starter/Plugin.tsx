import { Scroll, Text, View } from "nsh";
import { createGuide, OfferButton, type Guide } from "patina-sdk";

export const api = 5;

// Older API 5 hosts supply one immutable frame per render.
export const views = {
  guide(snapshot: Guide) {
    return mountedGuide(() => snapshot);
  },
};

export function mountedGuide(read: () => Guide) {
  const guide = createGuide(read);
  // The host offers up to nine positions. Keep the slots stable across updates.
  const rows = Array.from({ length: 9 }, (_, index) => {
    const slot = guide.row(index);
    const label = () => [slot.channel(), slot.title()].filter(Boolean).join(" · ");
    return () => !guide.covered() && slot.visible() ? (
      <View style={{ height: 60, flexShrink: 0 }}>
        <OfferButton command={slot.select} label={label} testID={"station-" + index}>
          <View style={{ flex: 1, justifyContent: "center", paddingHorizontal: 16 }}>
            <Text style={{ color: "#ffffff", fontSize: 18 }}>
              {() => (slot.focused() ? "› " : "") + label()}
            </Text>
          </View>
        </OfferButton>
      </View>
    ) : null;
  });
  return (
    <View style={{ flex: 1, backgroundColor: "#172331", padding: 12 }}>
      <Text style={{ color: "#a7d8ff", fontSize: 20 }}>
        {() => guide.covered() ? "" : "Guide  " + guide.time()}
      </Text>
      <Text style={{ color: "#ffffff" }}>
        {() => !guide.covered() && !guide.count() ? read().emptyMessage : ""}
      </Text>
      <Scroll style={{ flex: 1 }}>{rows}</Scroll>
    </View>
  );
}
