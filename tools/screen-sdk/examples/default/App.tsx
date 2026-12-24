import { mount, signal, View } from "nsh";
import { presentation } from "./Plugin";

function Preview() {
  const showMovie = signal(false);
  return (
    <View style={{ flex: 1, padding: 24, backgroundColor: "#171C20" }}>
      {() =>
        showMovie()
          ? presentation.DefaultMediaDetail({
              visible: true,
              seasonOnly: false,
              title: "Night Garden",
              metadata: "Short film · 12 min",
              plot: "A gardener watches the first moonflowers open.",
              titleSize: 24,
              bodySize: 16,
              titlePaddingRight: 0,
              gap: 12,
              buttonHeight: 48,
              buttonPaddingX: 16,
              buttonRadius: 6,
              buttonTextSize: 16,
              actions: [
                {
                  id: "back-to-guide",
                  title: "Back to Guide",
                  selected: false,
                  highlighted: true,
                  onPress: () => showMovie.set(false),
                },
              ],
            })
          : presentation.DefaultGuideEmpty({
              message: "No listings available",
              actionLabel: "Explore a short film",
              actionFocused: true,
              onAction: () => showMovie.set(true),
            })
      }
    </View>
  );
}

mount(Preview);
