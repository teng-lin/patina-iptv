import { Image, nativeModule, View } from "nsh";
import type { PipControlsFrame } from "./native";

const { PipControlsPilot } = nativeModule<typeof import("./native")>("patina/desktop");

const ACTION_BACK = 1;
const ACTION_CLOSE = 2;
const ACTION_LISTEN = 3;
const ACTION_PREVIOUS = 4;
const ACTION_PLAY_PAUSE = 5;
const ACTION_NEXT = 6;

export function PipControls(frame: PipControlsFrame & { controlsVisible?: boolean }) {
  if (!frame.mount) return null;
  const send = (action: number) =>
    PipControlsPilot.send({
      surface: frame.surface,
      mount: frame.mount,
      version: frame.version,
      action,
    });

  const button = (
    id: string,
    label: string,
    iconMarkup: string,
    size: number,
    action: number,
    extraStyle?: Record<string, unknown>,
  ) => (
    <View
      testID={id}
      accessible
      role="button"
      accessibilityLabel={label}
      class="bg-[#00000099] hover:bg-[#303030e0]"
      onPress={() => send(action)}
      style={{
        width: size,
        height: size,
        borderRadius: size / 2,
        alignItems: "center",
        justifyContent: "center",
        ...extraStyle,
      }}
    >
      <Image
        accessible={false}
        src={`data:image/svg+xml,${encodeURIComponent(iconMarkup)}`}
        style={{ width: size * 0.55, height: size * 0.55 }}
      />
    </View>
  );

  // The first badge pilot exposed hover visibility under a separate field.
  const controls = (frame.controlsVisible ?? frame.open) ? (
    <View
      style={{
        position: "absolute",
        top: 0,
        right: 0,
        bottom: 0,
        left: 0,
        pointerEvents: "box-none",
        backgroundColor: frame.scrimBg,
      }}
    >
      {button("pip-back", frame.backLabel, frame.backIcon, 32, ACTION_BACK, {
        position: "absolute",
        top: 8,
        left: 8,
      })}
      {button("pip-close", frame.closeLabel, frame.closeIcon, 32, ACTION_CLOSE, {
        position: "absolute",
        top: 8,
        right: 8,
      })}
      {frame.listenVisible
        ? button("pip-listen", frame.listenLabel, frame.listenIcon, 32, ACTION_LISTEN, {
            position: "absolute",
            bottom: 8,
            right: 8,
          })
        : null}
      <View
        style={{
          position: "absolute",
          top: 0,
          right: 0,
          bottom: 0,
          left: 0,
          alignItems: "center",
          justifyContent: "center",
          flexDirection: "row",
          gap: 16,
          pointerEvents: "box-none",
        }}
      >
        {frame.zappable
          ? button("pip-previous", frame.previousLabel, frame.previousIcon, 32, ACTION_PREVIOUS)
          : null}
        {button("pip-play", frame.playLabel, frame.playIcon, 48, ACTION_PLAY_PAUSE)}
        {frame.zappable
          ? button("pip-next", frame.nextLabel, frame.nextIcon, 32, ACTION_NEXT)
          : null}
      </View>
    </View>
  ) : null;

  return (
    <View
      testID="tsx-pip-controls"
      style={{ position: "absolute", top: 0, right: 0, bottom: 0, left: 0, pointerEvents: "box-none" }}
    >
      {frame.soundBadgeId ? (
        <View
          testID={frame.soundBadgeId}
          accessible
          accessibilityLabel={frame.soundBadgeLabel}
          style={{
            position: "absolute",
            left: 8,
            bottom: 8,
            width: 24,
            height: 24,
            borderRadius: 12,
            alignItems: "center",
            justifyContent: "center",
            backgroundColor: "#00000099",
            pointerEvents: "none",
          }}
        >
          <Image
            accessible={false}
            src={`data:image/svg+xml,${encodeURIComponent(frame.soundBadgeIcon)}`}
            style={{ width: 14, height: 14 }}
          />
        </View>
      ) : null}
      {controls}
    </View>
  );
}

// Rust supplies one typed frame per window from pip_window::chrome.
export function pipControlsChrome(frame: PipControlsFrame) {
  return PipControls(frame);
}
