import { computed, mount, signal, Text, View } from "nsh";
import { DefaultGuideHeader, DefaultGuideRuler, DefaultGuideEmpty } from "patina-sdk";

const later = signal(false);
const result = signal("");
const target = computed(() => later() ? "Clouds" : "Rain");
let bindings = 0;
mount(() => (
  <View style={{ flex: 1 }}>
    {DefaultGuideHeader({
      accentColor: () => "#ABCDEF",
      gameTitle: () => later() ? "" : "Final",
      gameNotice: () => later() ? "" : "Delayed",
      channelName: () => "Garden",
      favorite: () => !later(),
      programTitle: target,
      sourceLabel: () => "Local",
      timeSpan: () => "12–13",
      timeLeft: () => "15 min",
      live: () => !later(),
      progressPct: () => 75,
      description: () => "Forecast",
      menuLabel: () => "Options",
      bindMenu: () => {
        const name = target();
        const id = ++bindings;
        return () => result.set(name + " menu " + id);
      },
      slot: () => later() ? <Text>Replacement</Text> : null,
    })}
    <View style={{ height: 40 }}>
      {() => DefaultGuideRuler({
        dateTime: "Friday 12:45",
        nowLabel: "Now",
        onNow: later() ? undefined : () => later.set(true),
      })}
    </View>
    <View style={{ height: 120 }}>
      {DefaultGuideEmpty({
        message: "No listings",
        actionLabel: "Retry",
        actionFocused: true,
        onAction: () => result.set("Retried"),
      })}
    </View>
    <Text>{result}</Text>
  </View>
));
