import { mount, signal, Text, View } from "nsh";
import { DefaultFavoritesHeader, DefaultFavoritesMenu } from "patina-sdk";

function Preview() {
  const confirming = signal(false);
  const count = signal(2);
  function button(id: string, label: string, onPress: () => void) {
    return <View testID={id} role="button" accessible accessibilityLabel={label}
      onPress={onPress} style={{ minHeight: 48 }}><Text>{label}</Text></View>;
  }
  return <View style={{ flex: 1 }}>
    {() => confirming()
      ? DefaultFavoritesMenu({
          title: "Clear favorites?", message: "This removes both channels.",
          scale: 1, titleSize: 20, bodySize: 16,
          renderButtons: () => [
            button("cancel", "Cancel", () => confirming.set(false)),
            button("confirm", "Remove all", () => { count.set(0); confirming.set(false); }),
          ],
        })
      : DefaultFavoritesHeader({
          title: "Favorites", hint: count() + " of 2", titleSize: 20, captionSize: 16,
          renderToolbar: () => count() ? [button("clear", "Remove all", () => confirming.set(true))] : [],
        })}
  </View>;
}

mount(Preview);
