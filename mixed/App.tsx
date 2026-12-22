import { mount } from "nsh";
import { Window } from "nsh/desktop";
import { MixedRoot, SettingsBridge, settingsRenderer } from "./Settings";

const frames = await Promise.all([
  SettingsBridge.frame(0),
  SettingsBridge.frame(1),
  SettingsBridge.frame(2),
  SettingsBridge.frame(3),
]);

// The closed JS window keeps NSH from synthesizing another main window.
// Patina owns the actual main window, secondary windows and native surfaces.
// The closed window ID identifies the desktop bundle when Cargo stages it.
mount(() => (
  <>
    <Window id="tsx-root-mixed-ui-v1" open={false}>{null}</Window>
    <MixedRoot renderSettings={settingsRenderer(frames)} />
  </>
));
