import { Scroll, Text, View } from "nsh";
import {
  createGuide,
  OfferButton,
  revealRow,
  type Guide,
} from "patina-sdk";

export const api = 5;

const ink = "#101318";
const paper = "#F5F4EF";
const muted = "#A9B3C0";
const yellow = "#FFD45C";
const cell = "#1C222B";
const playing = "#78E1B7";

export const views = {
  guide(snapshot: Guide) {
    return mountedGuide(() => snapshot);
  },
};

export function mountedGuide(read: () => Guide) {
  const guide = createGuide(read);

  const focusedChannel = () => {
    const i = guide.focusIndex();
    return !guide.covered() && i >= 0
      ? guide.row(i).channel()
      : "";
  };

  const reveals = Array.from({ length: 9 }, (_, i) => {
    const slot = guide.row(i);
    return revealRow(
      () => !guide.covered() && slot.visible() && slot.focused(),
    );
  });

  const rows = Array.from({ length: 9 }, (_, i) => {
    const slot = guide.row(i);
    const reveal = reveals[i];

    const foreground = () => slot.focused() ? ink : paper;
    const secondary = () => slot.focused() ? "#493B16" : muted;
    const label = () =>
      [slot.channel(), slot.title()].filter(Boolean).join(" · ");

    return () => !guide.covered() && slot.visible() ? (
      <View
        testID={"trial-row-" + i}
        ref={reveal.ref}
        onLayout={reveal.onLayout}
        style={{
          height: 60,
          flexShrink: 0,
          flexDirection: "row",
          alignItems: "center",
          borderRadius: 7,
          backgroundColor: slot.focused() ? yellow : cell,
        }}
      >
        <OfferButton
          command={slot.select}
          label={label}
          testID={"trial-select-" + i}
        >
          <View
            style={{
              flex: 1,
              flexDirection: "row",
              alignItems: "center",
              paddingHorizontal: 14,
              gap: 14,
            }}
          >
            <View style={{ width: 12, alignItems: "center" }}>
              <Text
                style={{
                  fontSize: 16,
                  color: slot.focused() ? ink : playing,
                }}
              >
                {() => slot.focused() ? "›" : slot.playing() ? "●" : ""}
              </Text>
            </View>

            <View style={{ flex: 3, minWidth: 0 }}>
              <Text
                style={{ numberOfLines: 1, textOverflow: "ellipsis",
                  color: foreground(),
                  fontSize: 16,
                  fontWeight: "700",
                }}
              >
                {slot.channel}
              </Text>
            </View>

            <View style={{ flex: 5, minWidth: 0, gap: 2 }}>
              <Text
                style={{ numberOfLines: 1, textOverflow: "ellipsis",
                  color: foreground(),
                  fontSize: 16,
                  fontWeight: "600",
                }}
              >
                {slot.title}
              </Text>
              <Text
                style={{ numberOfLines: 1, textOverflow: "ellipsis", color: secondary(), fontSize: 12 }}
              >
                {() => {
                  const row = read().rows[i];
                  if (!row) return "";
                  return [
                    row.playing ? "Playing" : row.live ? "Live" : "",
                    row.timeSpan,
                  ].filter(Boolean).join("  ·  ");
                }}
              </Text>
            </View>

            <View style={{ flex: 4, minWidth: 0, gap: 2 }}>
              <Text
                style={{ numberOfLines: 1, textOverflow: "ellipsis", color: secondary(), fontSize: 15 }}
              >
                {() => slot.nextTitle() || "—"}
              </Text>
              <Text
                style={{ numberOfLines: 1, textOverflow: "ellipsis", color: secondary(), fontSize: 12 }}
              >
                {() => slot.nextTitle()
                  ? read().rows[i]?.next.timeSpan ?? ""
                  : ""}
              </Text>
            </View>

            <View style={{ width: 24, alignItems: "center" }}>
              <Text style={{ color: foreground(), fontSize: 18 }}>
                {() => slot.select() ? "▶" : ""}
              </Text>
            </View>
          </View>
        </OfferButton>

        <View style={{ width: 54, height: 52 }}>
          {() => slot.menu() ? (
            <OfferButton
              command={slot.menu}
              label={() => "Options · " + slot.channel()}
              testID={"trial-options-" + i}
            >
              <View
                style={{
                  flex: 1,
                  justifyContent: "center",
                  alignItems: "center",
                }}
              >
                <Text
                  style={{ fontSize: 22, color: foreground() }}
                >
                  …
                </Text>
              </View>
            </OfferButton>
          ) : null}
        </View>
      </View>
    ) : null;
  });

  const emptyCommand = () =>
    !guide.covered() && !guide.count()
      ? read().emptyAction.run
      : undefined;

  return (
    <View
      testID="trial-guide"
      style={{
        flex: 1,
        backgroundColor: ink,
        paddingHorizontal: 24,
        paddingVertical: 12,
      }}
    >
      {() => !guide.covered() ? (
        <View style={{ flex: 1 }}>
          <View
            style={{
              height: 66,
              flexDirection: "row",
              alignItems: "center",
              gap: 22,
            }}
          >
            <Text
              style={{
                fontSize: 26,
                fontWeight: "700",
                color: yellow,
              }}
            >
              DIAL
            </Text>

            <View testID="trial-focus" style={{ flex: 1, gap: 2 }}>
              <Text
                style={{ numberOfLines: 1, textOverflow: "ellipsis",
                  color: paper,
                  fontSize: 21,
                  fontWeight: "700",
                }}
              >
                {focusedChannel}
              </Text>
              <Text
                style={{ numberOfLines: 1, textOverflow: "ellipsis", color: muted, fontSize: 13 }}
              >
                {() => read().source}
              </Text>
            </View>

            <Text
              style={{ color: paper, fontSize: 18, fontWeight: "600" }}
            >
              {guide.time}
            </Text>
          </View>

          <View
            style={{
              height: 28,
              flexDirection: "row",
              alignItems: "center",
              paddingHorizontal: 14,
              gap: 14,
            }}
          >
            <View style={{ width: 12 }} />
            <Text style={{ flex: 3, color: muted, fontSize: 12 }}>
              CHANNEL
            </Text>
            <Text style={{ flex: 5, color: yellow, fontSize: 12 }}>
              NOW
            </Text>
            <Text style={{ flex: 4, color: muted, fontSize: 12 }}>
              NEXT
            </Text>
            <View style={{ width: 78 }} />
          </View>

          <Scroll
            style={{ flex: 1 }}
            contentStyle={{ gap: 5 }}
            onLayout={() => {
              const i = guide.focusIndex();
              if (i >= 0) reveals[i]?.onLayout();
            }}
          >
            {rows}

            {() => !guide.count() ? (
              <View
                style={{
                  padding: 24,
                  gap: 16,
                  alignItems: "center",
                }}
              >
                <Text style={{ color: paper, fontSize: 17 }}>
                  {() => read().emptyMessage}
                </Text>

                {() => emptyCommand() ? (
                  <View style={{ width: 220, height: 48 }}>
                    <OfferButton
                      command={emptyCommand}
                      label={() => read().emptyAction.label}
                      testID="trial-empty-action"
                    >
                      <View
                        style={{
                          flex: 1,
                          backgroundColor: yellow,
                          borderRadius: 7,
                          alignItems: "center",
                          justifyContent: "center",
                        }}
                      >
                        <Text
                          style={{
                            color: ink,
                            fontSize: 15,
                            fontWeight: "600",
                          }}
                        >
                          {() => read().emptyAction.label}
                        </Text>
                      </View>
                    </OfferButton>
                  </View>
                ) : null}
              </View>
            ) : null}
          </Scroll>
        </View>
      ) : null}
    </View>
  );
}
