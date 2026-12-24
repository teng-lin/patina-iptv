import { mount, signal, Text, View } from "nsh";
import {
  DefaultSports, DefaultSportsBody, DefaultSportsPreview, DefaultSportsRail,
} from "patina-sdk";

function App() {
  const status = signal("Ready");
  const group = { id: "group", title: "Pool A", active: true, isSwitch: false, checked: false };
  const toggle = { ...group, id: "scores", title: "Scores", isSwitch: true, checked: true };
  const panel = {
    visible: true, agenda: false, title: "Fixtures", league: "Cup", focusedTitle: "",
    eventTime: "12:00", watchState: "Live", okHint: "Watch", fixtureStatus: "Delayed",
    controls: [toggle], groups: [group],
  };
  const preview = {
    width: 160, height: 72, playing: true, canOpen: true, openLabel: "Watch game",
    idleLabel: "Idle", idleBackground: "#000000", caption: "Game A", captionFontFamily: "sans",
    captionFontSize: 14, captionPadX: 4, captionPadY: 2, backShown: true, backLabel: "Back",
    backBackground: "#333333", backIcon: "", backLeft: 0, backTop: 0, backSize: 24,
  };
  const row = { label: "Cup", icon: "", bottom: false, selected: true, color: "#ffffff",
    background: "#112233", height: 32, sideMargin: 2 };
  const rail = { visible: true, expanded: false, width: 100, background: "#112233",
    gap: 2, margin: 2, padding: 2, radius: 2, iconSize: 16, textSize: 14, fontFamily: "sans",
    rows: [row, { ...row, bottom: true, label: "More" }] };
  return (
    <View style={{ flex: 1 }}>
      <Text>{status()}</Text>
      {DefaultSports({ ...panel, agenda: true }, item => status.set(item.id), item => status.set("Options " + item.id))}
      {DefaultSports({ ...panel, controls: [] }, () => {}, () => {})}
      {DefaultSportsBody({ visible: true, emptyMessage: "No games",
        nextSchedule: { label: "Tomorrow", selected: false },
        bodyStyle: { scale: 1, titleSize: 14, controlSize: 12, controlHeight: 32,
          fontFamily: "sans", controlBackground: "#112233", controlColor: "#ffffff" },
      }, () => status.set("Next"))}
      {DefaultSportsPreview({ ...panel, preview }, () => status.set("Opened"), () => status.set("Returned"))}
      {DefaultSportsRail({ ...panel, rail }, item => status.set("Tab " + item.label))}
      <View testID="hidden">
        {DefaultSports({ ...panel, visible: false }, () => {}, () => {})}
        {DefaultSportsRail({ ...panel, rail, agenda: true }, () => {})}
        {DefaultSportsPreview({ ...panel, preview, agenda: true }, undefined, undefined)}
      </View>
    </View>
  );
}
mount(App);
