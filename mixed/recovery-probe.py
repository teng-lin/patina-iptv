"""Create a Lab bundle source that replays Details from before a startup retry."""
from pathlib import Path
import sys

source = Path("mixed/Recovery.tsx").read_text()
source = source.replace("import { nativeModule }", "import { nativeModule, signal, Text, View }")
source = source.replace("import type { RecoveryFrame }", "import type { RecoveryCommand, RecoveryFrame }")
anchor = "export function StartupRecovery(frame: RecoveryFrame) {"
assert source.count(anchor) == 1
source = source.replace(anchor, """const replayed = signal(false);
let previousDetails: RecoveryCommand | undefined;

""" + anchor)
start = source.index("  const send = (action: number) =>")
end = source.index("\n\n  return presentation()", start)
source = source[:start] + """  const send = (action: number) => {
    const command: RecoveryCommand = {
      mount,
      version,
      action,
    };
    if (frame.buttons[action]?.id === "store-recovery-details-button") {
      if (!previousDetails) {
        previousDetails = command;
      } else if (frame.retryFailed && !replayed()) {
        RecoveryPilot.send(previousDetails);
        replayed.set(true);
        return;
      }
    }
    RecoveryPilot.send(command);
  };""" + source[end:]
anchor = "  return presentation().DefaultRecovery({"
assert source.count(anchor) == 1
source = source.replace(anchor, "  const controls = presentation().DefaultRecovery({")
anchor = "    notice: frame.notice,\n  });"
assert source.count(anchor) == 1
source = source.replace(anchor, anchor + """
  return (
    <View>
      {controls}
      {() => replayed()
        ? <Text testID="stale-recovery-command-sent">Replay sent</Text>
        : null}
    </View>
  );""")
Path(sys.argv[1]).write_text(source)
