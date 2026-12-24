import { mount, signal, Text, View } from "nsh";
import { renderDefaultSettingsRow, renderDefaultSettingsRows, type DefaultSettingsRow } from "patina-sdk";

const palette = { textFactor: 1.25, accentMain: "#557799", accentLight: "#88bbdd", altBg: "#223344" };
const rows: DefaultSettingsRow[] = [
  { id: "section", title: "Sources", heading: true },
  { id: "example", title: "Example", active: true, playlist: true, focusedMore: true,
    note: "Sample note", swatch: "#abcdef", value: "✓ Online", moreLabel: "Options", deleteLabel: "Remove" },
  { id: "locked", title: "Locked", disabled: true, playlist: true },
  { id: "toggle", title: "Show labels", toggle: true },
];
const log = signal("idle");
const reveal = { ref: () => {}, onLayout: () => {} };
mount(() => <View style={{ flex: 1 }}>
  {renderDefaultSettingsRows("row-list", () => {}, () => {}, () => rows.map(item =>
    renderDefaultSettingsRow(palette, item, {
      press: () => log.set("press " + item.id),
      hold: () => log.set("hold " + item.id),
      more: () => log.set("more " + item.id),
      remove: () => log.set("remove " + item.id),
    }, reveal)))}
  <Text>{() => log()}</Text>
</View>);
