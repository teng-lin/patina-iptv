"""Build a test-only control that replays obsolete or misrouted commands."""
from pathlib import Path
import sys

source = Path("mixed/App.tsx").read_text()
source = source.replace("import { mount,", "import { signal, mount,")
source = source.replace("function Pages(read: () => Frame) {", """
let previous: {surface: number; mount: number; version: number; action: number; input: string} | undefined;
function Pages(read: () => Frame) {
  const tested = signal(false);
  const probe = () => {
    const panel = read();
    const close = {surface: panel.surface, mount: panel.mount, version: panel.version,
                   action: panel.close, input: ""};
    if (previous) {
      if (previous.surface === close.surface && previous.mount === close.mount) {
        throw new Error("Settings reused the previous binding");
      }
      SettingsPilot.send(previous);
    }
    const other = peer();
    if (other.close) {
      SettingsPilot.send({...close, surface: other.surface, version: other.version,
                          action: other.close});
    }
    SettingsPilot.send({...close, version: close.version - 1});
    SettingsPilot.send({...close, mount: close.mount + 1});
    SettingsPilot.send({...close, action: 0});
    previous = close;
    tested.set(true);
  };
""")
anchor = "return <SettingsPagesLayout read={read} sender={sender} />;"
replacement = """return (
      <SettingsPagesLayout
        read={read}
        sender={sender}
        probeSlot={
          <View testID="probe" onPress={probe} style={{ height: 30 }}>
            {() => (tested() ? <Text testID="probed">done</Text> : <Text>probe</Text>)}
          </View>
        }
      />
    );"""
assert anchor in source, "SettingsPagesLayout anchor missing in mixed/App.tsx"
source = source.replace(anchor, replacement, 1)
assert 'testID="probe"' in source
Path(sys.argv[1]).write_text(source)
