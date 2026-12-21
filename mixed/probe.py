"""Build a test-only control that replays obsolete or misrouted commands."""
from pathlib import Path
import sys

source = Path("mixed/App.tsx").read_text()
source = source.replace("function Settings(panel: Frame) {", """
let previous;
function Settings(panel: Frame) {
  const tested = signal(false);
  const probe = () => {
    const close = {surface: panel.surface, mount: panel.mount, version: panel.version,
                   action: panel.close, input: ""};
    if (previous) SettingsPilot.send(previous);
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
source = source.replace('{action("close","Close",panel.close)}', """
<View testID="probe" onPress={probe} style={{height:30}}>
  {() => tested() ? <Text testID="probed">done</Text> : <Text>probe</Text>}
</View>
{action("close","Close",panel.close)}""")
assert 'testID="probe"' in source
Path(sys.argv[1]).write_text(source)
