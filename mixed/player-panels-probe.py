"""Add controls to capture and replay one command from the mounted info panel."""

from pathlib import Path
import sys

source = Path("mixed/PlayerPanels.tsx").read_text()
source = source.replace("import { nativeModule }", "import { signal, nativeModule, Text, View }", 1)
source = source.replace(
    "import type { PlayerPanelFrame }",
    "import type { PlayerPanelCommand, PlayerPanelFrame }",
    1,
)
anchor = "export function PlayerPanels(panel: PlayerPanelFrame) {"
assert source.count(anchor) == 1
source = source.replace(anchor, """
let captured: PlayerPanelCommand | undefined;
let capturedActions = "";
const actionStates = (panel: PlayerPanelFrame) =>
  JSON.stringify(panel.actions.map(({ action, label, description, disabled }) =>
    ({ action, label, description, disabled })));

""" + anchor)
anchor = "  if (panel.actions.length === 0) return null;"
assert source.count(anchor) == 1
source = source.replace(anchor, anchor + """
  const outcome = signal("");
  const save = () => {
    const more = panel.actions.find((item) => item.label === "More controls");
    if (!more) throw new Error("Expected More controls in the info panel");
    captured = { surface: panel.surface, mount: panel.mount, version: panel.version, action: more.action };
    capturedActions = actionStates(panel);
    outcome.set("saved");
  };
  const replay = async () => {
    if (!captured) throw new Error("Capture a player panel command first");
    const accepted = await PlayerPanelsPilot.send(captured);
    outcome.set(accepted ? "unexpected-acceptance"
      : captured.mount !== panel.mount ? "stale-mount"
      : captured.version !== panel.version && capturedActions === actionStates(panel)
        ? "stale-version" : "unexpected-rejection");
  };
""")
# Keep the replay controls inside the panel for surface-scoped selectors.
renderer = Path("mixed/DefaultPlayerPanels.tsx").read_text()
anchor = "      {panel.actions.map"
assert renderer.count(anchor) == 1
renderer = renderer.replace(anchor, "      {panel.probe}\n" + anchor)
renderer = renderer.replace("  focusBorder: string;", '  probe?: import("nsh").JSX.Element;\n  focusBorder: string;')
Path(sys.argv[1]).with_name("DefaultPlayerPanels.tsx").write_text(renderer)

anchor = "  return presentation().DefaultPlayerPanels({"
assert source.count(anchor) == 1
source = source.replace(anchor, anchor + """
    probe: <>
      <View testID="player-panel-save" onPress={save}><Text>Save command</Text></View>
      <View testID="player-panel-replay" onPress={replay}><Text>Replay command</Text></View>
      {() => outcome() ? <Text testID={`player-panel-${outcome()}`}>{outcome()}</Text> : null}
    </>,
""")
Path(sys.argv[1]).write_text(source)
