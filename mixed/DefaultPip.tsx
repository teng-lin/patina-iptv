import { Image, View } from "nsh";

export interface DefaultPipButton {
  label: string;
  icon: string;
  onPress: () => void;
}

export interface DefaultPipProps {
  badge?: { id: string; label: string; icon: string };
  controls?: {
    scrimBg: string;
    back: DefaultPipButton;
    close: DefaultPipButton;
    listen?: DefaultPipButton;
    previous?: DefaultPipButton;
    play: DefaultPipButton;
    next?: DefaultPipButton;
  };
}

/** Overlay a positioned video surface. The sound badge persists between hovers. */
export function DefaultPip(props: DefaultPipProps) {
  const button = (
    id: string,
    { label, icon, onPress }: DefaultPipButton,
    size: number,
    extraStyle?: Record<string, unknown>,
  ) => (
    <View
      testID={id}
      accessible
      role="button"
      accessibilityLabel={label}
      class="bg-[#00000099] hover:bg-[#303030e0]"
      onPress={onPress}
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
        src={`data:image/svg+xml,${encodeURIComponent(icon)}`}
        style={{ width: size * 0.55, height: size * 0.55 }}
      />
    </View>
  );

  const overlay = props.controls ? (
    <View
      style={{
        position: "absolute",
        top: 0,
        right: 0,
        bottom: 0,
        left: 0,
        pointerEvents: "box-none",
        backgroundColor: props.controls.scrimBg,
      }}
    >
      {button("pip-back", props.controls.back, 32, {
        position: "absolute",
        top: 8,
        left: 8,
      })}
      {button("pip-close", props.controls.close, 32, {
        position: "absolute",
        top: 8,
        right: 8,
      })}
      {props.controls.listen
        ? button("pip-listen", props.controls.listen, 32, {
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
        {props.controls.previous
          ? button("pip-previous", props.controls.previous, 32)
          : null}
        {button("pip-play", props.controls.play, 48)}
        {props.controls.next
          ? button("pip-next", props.controls.next, 32)
          : null}
      </View>
    </View>
  ) : null;

  return (
    <>
      {props.badge ? (
        <View
          testID={props.badge.id}
          accessible
          accessibilityLabel={props.badge.label}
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
            src={`data:image/svg+xml,${encodeURIComponent(props.badge.icon)}`}
            style={{ width: 14, height: 14 }}
          />
        </View>
      ) : null}
      {overlay}
    </>
  );
}
