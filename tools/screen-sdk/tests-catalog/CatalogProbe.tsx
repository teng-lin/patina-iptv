// Private Lab only. The API 5 plugin never sees a pilot or native stamp.
import { Text, View, type JSX } from "nsh";
import type { CatalogFrame, CatalogCommand } from "./native";

export function catalogProbe(
  content: JSX.Element | null, read: () => CatalogFrame, send: (command: CatalogCommand) => void,
) {
  let saved: CatalogCommand | undefined;
  const button = (id: string, run: () => void) => (
    <View testID={"catalog-" + id} accessible role="button" accessibilityLabel={id}
      style={{ height: 44 }} onPress={run}><Text>{id}</Text></View>
  );
  return (
    <View style={{ flex: 1 }}>
      {content}
      {() => {
        const { surface, visible, mount, version, previous, next, back } = read();
        if (!visible || surface !== 0 || previous || !next || !back) return null;
        const command = { surface, mount, version, action: next };
        const challenge = (bad: CatalogCommand) => {
          send(bad);
          send({ ...command, action: back });
        };
        const held = saved;
        return (
          <View>
            {button("save-next", () => { saved = command; send(command); })}
            {held && held.mount === mount && held.version !== version && held.action === next
              ? button("stale", () => challenge(held)) : null}
            {button("unknown-mount", () => challenge({ ...command, mount: mount + 1 }))}
            {button("unknown-action", () => challenge({ ...command, action: 2147483647 }))}
          </View>
        );
      }}
    </View>
  );
}
