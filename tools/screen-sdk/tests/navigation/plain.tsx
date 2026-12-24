import { View } from "nsh";
import type { Draw } from "./Host";

/** The pages drawn with nsh alone, as a packaged view must. */
export const plain: Draw = {
  render: (pages, page) => (
    <View style={{ height: 300 }}>
      <Each of={pages()} key={(item) => item}>
        {(item, index) => {
          const own = item();
          const covered = () => index() !== pages().length - 1;
          return (
            <View accessibilityElementsHidden={covered()}
              style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0, visibility: covered() ? "hidden" : "visible" }}>
              {page(own)}
            </View>
          );
        }}
      </Each>
    </View>
  ),
};
