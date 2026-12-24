import { nativeModule, View } from "nsh";
import type { PipControlsFrame } from "./native";
import { presentation } from "./Presentation";

const { PipControlsPilot } = nativeModule<typeof import("./native")>("patina/desktop");

const ACTION_BACK = 1;
const ACTION_CLOSE = 2;
const ACTION_LISTEN = 3;
const ACTION_PREVIOUS = 4;
const ACTION_PLAY_PAUSE = 5;
const ACTION_NEXT = 6;

export function PipControls(frame: PipControlsFrame) {
  if (!frame.mount) return null;
  const { surface, mount, version } = frame;
  const button = (label: string, icon: string, action: number) => ({
    label,
    icon,
    onPress: () => PipControlsPilot.send({ surface, mount, version, action }),
  });

  return (
    <View
      testID="tsx-pip-controls"
      style={{ position: "absolute", top: 0, right: 0, bottom: 0, left: 0, pointerEvents: "box-none" }}
    >
      {presentation().DefaultPip({
        badge: frame.soundBadgeId
          ? { id: frame.soundBadgeId, label: frame.soundBadgeLabel, icon: frame.soundBadgeIcon }
          : undefined,
        controls: frame.open
          ? {
              scrimBg: frame.scrimBg,
              back: button(frame.backLabel, frame.backIcon, ACTION_BACK),
              close: button(frame.closeLabel, frame.closeIcon, ACTION_CLOSE),
              listen: frame.listenVisible
                ? button(frame.listenLabel, frame.listenIcon, ACTION_LISTEN)
                : undefined,
              previous: frame.zappable
                ? button(frame.previousLabel, frame.previousIcon, ACTION_PREVIOUS)
                : undefined,
              play: button(frame.playLabel, frame.playIcon, ACTION_PLAY_PAUSE),
              next: frame.zappable ? button(frame.nextLabel, frame.nextIcon, ACTION_NEXT) : undefined,
            }
          : undefined,
      })}
    </View>
  );
}

// Rust supplies one typed frame per window from pip_window::chrome.
export function pipControlsChrome(frame: PipControlsFrame) {
  return PipControls(frame);
}
