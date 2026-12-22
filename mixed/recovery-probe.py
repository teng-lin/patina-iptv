"""Create a Lab bundle source that replays Details from before a startup retry."""
from pathlib import Path
import sys

source = Path("mixed/Recovery.tsx").read_text()
source = source.replace("import { nativeModule,", "import { nativeModule, signal,")
source = source.replace("import type { RecoveryFrame }", "import type { RecoveryCommand, RecoveryFrame }")
anchor = "export function StartupRecovery(frame: RecoveryFrame) {"
assert source.count(anchor) == 1
source = source.replace(anchor, """const replayed = signal(false);
let previousDetails: RecoveryCommand | undefined;

""" + anchor)
start = source.index("  const send = (action: number) =>")
end = source.index("\n\n  return (", start)
source = source[:start] + """  const send = (action: number) => {
    const command: RecoveryCommand = {
      mount: frame.mount,
      version: frame.version,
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
anchor = '{frame.retryFailed ? ('
assert source.count(anchor) == 1
source = source.replace(anchor, '''{() => replayed()
        ? <Text testID="stale-recovery-command-sent">Replay sent</Text>
        : null}
      ''' + anchor)
Path(sys.argv[1]).write_text(source)
