import { mount, signal, View } from "nsh";
import { DefaultCustomGroups } from "patina-sdk";

function Preview() {
  const result = signal("Ready");
  return (
    <View style={{ flex: 1, paddingHorizontal: 48, paddingVertical: 24 }}>
      {() => DefaultCustomGroups({
        title: "Groups", caption: "Organize", status: result(), summary: "Two groups",
        close: result() === "Closed" ? null : "Close", disabled: result() === "Closed",
        onClose: () => result.set("Closed"),
        font: "sans-serif", text: "#ffffff", secondary: "#aaaaaa", closeBackground: "#222222",
        titleSize: 20, captionSize: 14, bodySize: 16, summarySize: 14, itemSize: 16, buttonSize: 16,
        gap: 4, rowHeight: 44, rowMargin: 2, rowPadding: 10, actionsHeight: 110,
        closeHeight: 48, closePadding: 8, radius: 4,
        actions: ["East", "West"].map(label => ({
          id: "group-" + label, label, focused: label === "West",
          background: "#111111", color: "#eeeeee", onPress: () => result.set("Selected " + label),
        })),
      })}
    </View>
  );
}

mount(Preview);
