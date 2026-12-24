import { mount, signal, Text, View } from "nsh";
import {
  DefaultPlaylistsHeader, DefaultPlaylistsModal,
  type DefaultPlaylistsAction, type DefaultPlaylistsHeaderProps, type DefaultPlaylistsModalProps,
} from "patina-sdk";

const status = signal("Idle");
const action: DefaultPlaylistsAction = {
  testID: "add", title: "Add list", active: false, focused: true, destructive: false,
  disabled: false, onPress: () => status.set("Adding"),
};
const header: DefaultPlaylistsHeaderProps = {
  title: "Lists", closeLabel: "Close", headerDisabled: true, statusSummary: "Two lists",
  hint: "Choose a list", actions: [action], onClose: () => status.set("Closed"),
};
const modal: DefaultPlaylistsModalProps = {
  sheetKind: "actions", sheetSidePanel: true, sheetTestId: "sheet", sheetTitle: "Sample",
  sheetSubtitle: "Two channels", sheetNotice: "Offline", sheetNoticeError: true,
  sheetWarning: "", onDismiss: () => status.set("Dismissed"),
  sheetActions: [{ ...action, testID: "remove", title: "Remove list", focused: false,
    destructive: true, onPress: () => status.set("Removing") }],
};

mount(() => (
  <View style={{ flex: 1, flexDirection: "row" }}>
    <View style={{ flex: 1 }}>
      <DefaultPlaylistsHeader {...header} />
      <Text>{() => status()}</Text>
    </View>
    <View style={{ width: 450 }}>
      <DefaultPlaylistsModal {...modal} />
    </View>
  </View>
));
