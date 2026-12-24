import { mount, signal, Text, View } from "nsh";
import { DefaultMediaBrowse, DefaultMediaDetail } from "patina-sdk";

function Preview() {
  const result = signal("Idle");
  const press = (name: string) => () => result.set(result() + " " + name);
  const detail = {
    visible: true, seasonOnly: false, title: "Moon", metadata: "2026", plot: "A trip",
    titleSize: 18, bodySize: 14, gap: 4, titlePaddingRight: 8, buttonHeight: 36,
    buttonPaddingX: 8, buttonRadius: 4, buttonTextSize: 14,
    actions: [
      { id: "play", title: "Play", selected: true, highlighted: true, onPress: press("play") },
      { id: "off", title: "Unavailable", selected: false, highlighted: false },
      { id: "vod-season", title: "Season", selected: false, highlighted: false, onPress: press("season") },
    ],
  };
  const style = { fontFamily: "sans-serif", fontSize: 14, color: "#ffffff", focusedColor: "#000000",
    focusedBg: "#ffffff", touchSize: 36, radius: 4, scale: 1 };
  const tool = { id: "sort", icon: "", label: "Sort", focused: false, onPress: press("sort") };
  return (
    <View style={{ flex: 1 }}>
      <Text>{result()}</Text>
      {DefaultMediaDetail(detail)}
      {DefaultMediaDetail({ ...detail, seasonOnly: true })}
      {DefaultMediaDetail({ ...detail, visible: false })}
      {DefaultMediaBrowse({ ...style, part: "empty", text: "Nothing here" })}
      {DefaultMediaBrowse({ ...style, part: "heading", text: "Movies", onPress: press("movies") })}
      {DefaultMediaBrowse({ ...style, part: "source", sourceFocused: true, sourceLabel: "Local", onPress: press("local") })}
      {DefaultMediaBrowse({ ...style, part: "tools", tools: [tool], renderCatalog: () => <Text>Catalog</Text> })}
      <View style={{ height: 160 }}>
        {DefaultMediaBrowse({ ...style, part: "navigation", navWidth: 160, navExpanded: true,
          showClose: true, closeLabel: "Close", closeIcon: "", onClose: press("close"), panelBg: "#222222",
          tabs: [{ ...tool, id: "shows", label: "Shows", selected: true, onPress: press("shows") }] })}
      </View>
    </View>
  );
}
mount(Preview);
