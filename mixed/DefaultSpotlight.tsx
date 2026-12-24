import { View, type JSX } from "nsh";

export interface DefaultSpotlightProps {
  sports: JSX.Element | null;
  expandedRail?: {
    width: number;
    navigation: JSX.Element | null;
  };
}

export function DefaultSpotlight(props: DefaultSpotlightProps) {
  return (
    <View style={{ flex: 1 }}>
      {props.sports}
      {props.expandedRail ? (
        <View
          style={{
            position: "absolute",
            top: 0,
            bottom: 0,
            left: 0,
            width: props.expandedRail.width,
          }}
        >
          {props.expandedRail.navigation}
        </View>
      ) : null}
    </View>
  );
}
