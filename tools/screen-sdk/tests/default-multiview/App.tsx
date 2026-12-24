import { mount, signal, Text, View } from "nsh";
import { DefaultMultiviewControls, DefaultMultiviewMenu } from "patina-sdk";

const presses = signal("Start");
const record = (name: string) => () => presses.set(presses() + " " + name);
const controls = {
  radius: 6, textSize: 16, background: "#123456", mutedText: "#abcdef",
  hint: "", limit: "", size: 0,
};
const add = { testID: "add", label: "Add screen", text: "Add", icon: "", onPress: record("A") };
const tile = {
  testID: "remove", label: "Remove River", text: "",
  icon: '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><path d="M0 7h16v2H0z"/></svg>',
  onPress: record("R"),
};

mount(() => (
  <View style={{ flex: 1 }}>
    <DefaultMultiviewControls {...controls} hint="Choose a tile"
      buttons={[{ ...add, testID: "hidden", text: "Hidden" }]} />
    <DefaultMultiviewControls {...controls} limit="2 of 4" buttons={[add]} />
    <DefaultMultiviewControls {...controls} size={40} buttons={[tile]} />
    {DefaultMultiviewMenu({
      rowHeight: 44, rowGap: 2, rowInset: 12, radius: 6, textSize: 16,
      rows: [
        { label: "Listen", focused: false, onPress: record("L") },
        { label: "Expand", focused: true, onPress: record("E") },
      ],
    })}
    <Text>{() => presses()}</Text>
  </View>
));
