import { nativeModule } from "nsh";
import type { PlayBarHeaderFrame, PlayBarFrame, PlayBarGroup } from "./native";
import { presentation } from "./Presentation";
import { type DefaultPlayBarItem } from "./DefaultUI";

const { PlayBarPilot, NativePlayBarVolume } =
  nativeModule<typeof import("./native")>("patina/desktop");

export function PlayBar(panel: PlayBarFrame) {
  if (!panel.open) return null;
  const send = (action: number) => PlayBarPilot.send({
    surface: panel.surface, mount: panel.mount, version: panel.version, action,
  });
  const bind = (group: PlayBarGroup) => group.items.map((item): DefaultPlayBarItem => {
    if (item.volume) {
      return { volume: <NativePlayBarVolume surface={panel.surface} mount={panel.mount} /> };
    }
    return {
      id: item.id, title: item.title, description: item.description, onPress: () => send(item.action),
      width: item.width, iconMarkup: item.iconMarkup, textLabel: item.textLabel, opacity: item.opacity,
      borderColor: item.borderColor, background: item.background, selected: item.selected,
      disabled: item.disabled, busy: item.busy, pressed: item.pressed, expanded: item.expanded,
      hasPopup: item.hasPopup,
    };
  });
  const [adjust, browse, transport, program, view] = panel.groups;
  return presentation().DefaultPlayBar({
    buttonSize: panel.buttonSize, buttonGap: panel.buttonGap, groupGap: panel.groupGap,
    textSize: panel.textSize, leadingWidth: panel.leadingWidth, trailingWidth: panel.trailingWidth,
    groups: [bind(adjust), bind(browse), bind(transport), bind(program), bind(view)],
  });
}

export function playBarHeader(header: PlayBarHeaderFrame) {
  return presentation().DefaultPlayBarHeader(header);
}
