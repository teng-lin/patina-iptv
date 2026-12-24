"""Add synthetic replay controls to a scratch copy of the TSX tile menu."""
from pathlib import Path
import sys

source = Path("mixed/Multiview.tsx").read_text(encoding="utf-8")
source = source.replace("import { nativeModule }", "import { signal, nativeModule, Text, View }", 1)
source = source.replace("export function MultiviewMenu(", """
let captured: (() => Promise<boolean>) | undefined;
const result = signal("");

export function MultiviewMenu(""", 1)
source = source.replace("  return presentation().DefaultMultiviewMenu(", "  const rows = presentation().DefaultMultiviewMenu(", 1)
ending = "  });\n}\n"
assert source.endswith(ending) and "const rows = presentation().DefaultMultiviewMenu" in source
source = source[:-len(ending)] + """  });
  const remove = frame.labels.indexOf("Remove screen");
  return <>
    {rows}
    <View testID="multiview-capture" onPress={() => {
      if (remove < 0) throw new Error("No Remove screen command to capture");
      captured = () => send(remove);
      result.set("multiview-captured");
    }}><Text>Capture</Text></View>
    <View testID="multiview-replay" onPress={async () => {
      if (!captured) throw new Error("No captured multiview command");
      result.set(await captured() ? "multiview-accepted" : "multiview-rejected");
    }}><Text>Replay</Text></View>
    {() => <Text testID={result()}>Probe result</Text>}
  </>;
}
"""
Path(sys.argv[1]).write_text(source, encoding="utf-8")
