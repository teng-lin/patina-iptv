import { mount, signal, Text, View } from "nsh";
import { DefaultSpotlight } from "patina-sdk";

function Preview() {
  const expanded = signal(false);
  return (
    <View style={{ flex: 1 }}>
      {() => DefaultSpotlight({
        sports: (
          <View testID="fixture" style={{ flex: 1 }} onPress={() => expanded.set(true)}>
            <Text>North field</Text>
          </View>
        ),
        expandedRail: expanded() ? {
          width: 124,
          navigation: (
            <View testID="rail" style={{ flex: 1 }} onPress={() => expanded.set(false)}>
              <Text>Close</Text>
            </View>
          ),
        } : undefined,
      })}
    </View>
  );
}

mount(Preview);
