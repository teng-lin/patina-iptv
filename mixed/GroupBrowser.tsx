import { computed, effect, nativeModule, signal, untracked, View, type Accessor } from "nsh";
import type { GroupBrowserFrame, GroupBrowserKey } from "./native";
import { popups, withdrawPopup } from "./ScreenSlot";
import type { GroupEntry, GroupList } from "./ViewSDK";

const { GroupBrowserPilot } = nativeModule<typeof import("./native")>("patina/desktop");
const PAGE = 8;

/** One opening of the group list. The highlight is only here. Patina resolves
 * each choice again, by the version of the frame that offered it. */
function Opening({ mount, read, draw }: {
  mount: number; read: Accessor<GroupBrowserFrame>; draw: NonNullable<NonNullable<ReturnType<typeof popups>>["groups"]>;
}) {
  const first = untracked(read);
  const at = signal(Math.max(0, first.selected));
  const keys = signal(false);
  // A list opened by the key that also chose it must not replay that key.
  let seen = first.inputs.at(-1)?.sequence ?? 0;
  const send = (frame: GroupBrowserFrame, index: number, part: { options?: boolean; close?: boolean; keyboard?: boolean }) => {
    if (frame.mount !== mount) return;
    const { surface, version } = frame;
    GroupBrowserPilot.send({ surface, mount, version, index, options: false, close: false, keyboard: false, ...part });
  };
  effect(() => {
    const frame = read();
    if (frame.mount !== mount) return;
    untracked(() => {
      const last = frame.rows.length - 1;
      if (at() > last) at.set(Math.max(0, last));
      for (const input of frame.inputs) {
        if (input.sequence <= seen) continue;
        seen = input.sequence;
        keys.set(true);
        if (input.step) at.set(Math.max(0, Math.min(last, at() + input.step * (input.page ? PAGE : 1))));
        else if (last >= 0) send(frame, at(), { options: input.options, keyboard: true });
      }
    });
  });
  const rows = computed(() => {
    const frame = read();
    return Object.freeze(frame.rows.map(({ name, expanded, options }, index): GroupEntry => Object.freeze({
      name, expanded: expanded ?? undefined, selected: index === frame.selected,
      choose: () => send(frame, index, {}),
      more: options ? () => send(frame, index, { options: true }) : undefined,
    })));
  });
  const list = computed((): GroupList => {
    const frame = read();
    return Object.freeze({
      title: frame.title, closeLabel: frame.closeLabel, moreLabel: frame.optionsLabel, overPlayer: frame.player,
      keys: keys(), focused: at(), entries: rows(), close: () => send(frame, 0, { close: true }),
    });
  });
  const drawn = untracked(() => {
    try {
      return draw(list);
    } catch {
      return null; // Do not log private frame values.
    }
  });
  if (!drawn) withdrawPopup("groups", draw);
  return <View testID="group-browser" style={{ flex: 1 }}>{drawn}</View>;
}

/** Undefined while the installed guide has no list of its own, so Patina's opens. */
export function groupBrowserRenderer(frames: readonly Accessor<GroupBrowserFrame>[]) {
  const render = ({ surface, mount }: GroupBrowserKey) => {
    const read = frames[surface], draw = untracked(popups)?.groups;
    return <View style={{ flex: 1 }}>{surface < frames.length && draw ? <Opening mount={mount} read={read} draw={draw} /> : null}</View>;
  };
  return () => (typeof popups()?.groups === "function" ? render : undefined);
}
