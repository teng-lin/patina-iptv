import { mount, nativeModule, View } from "nsh";
import { editorFor } from "../TextEditor";
import { SettingsBridge, Settings, Pages } from "../Settings";

const { MixedRoot } = nativeModule<typeof import("../native")>("patina/desktop");
const main = await SettingsBridge.frame(0);

// Android tablet owns one native player surface (surface 0), no desktop
// Window, and no secondary peer/lab slots.
mount(() => (
  <MixedRoot
    primarySettingsOnly={true}
    renderSettings={({ surface }) =>
      surface === 0 ? (
        <View testID="tsx-settings" style={{ flex: 1, pointerEvents: "box-none" }}>
          {editorFor(main, SettingsBridge, Settings, Pages)}
        </View>
      ) : null
    }
  />
));
