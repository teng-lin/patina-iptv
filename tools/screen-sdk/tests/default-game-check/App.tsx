import { mount, signal, Text, View } from "nsh";
import { DefaultGameCheck } from "patina-sdk";

const actions = signal("Start");
const record = (name: string) => actions.set(actions() + " " + name);

mount(() => (
  <View style={{ flex: 1 }}>
    <Text>{() => actions()}</Text>
    {() => DefaultGameCheck({
      matchday: actions() !== "Start",
      hint: actions() === "Start Later",
      stacked: actions() !== "Start",
      caption: "Cup", question: "Right game?", explanation: "Check the teams",
      listing: "River v Hill", saveNote: "Remember this choice",
      laterLabel: "Later", yesLabel: "Yes", noLabel: "No", findLabel: "Find",
      focus: "yes", showFocus: true, width: 360, maxWidth: 340,
      marginRight: 12, marginBottom: 16,
      onLater: () => record("Later"),
      onExpand: () => record("Expand"),
      onYes: () => record("Yes"),
      onNo: () => record("No"),
      onFind: () => record("Find"),
    })}
  </View>
));
