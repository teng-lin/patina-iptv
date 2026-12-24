import { Image, type ImageAsset, Text, View } from "nsh";

export interface DefaultRailItemProps {
  label: string;
  icon: string | ImageAsset;
  selected: boolean;
  expanded: boolean;
  color: string;
  background: string;
  height: number;
  sideMargin: number;
  gap: number;
  margin: number;
  padding: number;
  radius: number;
  iconSize: number;
  textSize: number;
  fontFamily: string;
  onPress: () => void;
}

/** A navigation tab whose accessible label remains available when collapsed. */
export function DefaultRailItem(props: DefaultRailItemProps) {
  return (
    <View
      accessible
      role="tab"
      accessibilityLabel={props.label}
      accessibilityState={{ selected: props.selected }}
      onPress={props.onPress}
      style={{
        height: props.height,
        marginHorizontal: props.sideMargin,
        marginVertical: props.margin,
        paddingHorizontal: props.padding,
        flexDirection: "row",
        alignItems: "center",
        gap: props.gap,
        borderRadius: props.radius,
        backgroundColor: props.background,
        overflow: "hidden",
      }}
    >
      <Image
        src={props.icon}
        style={{
          width: props.iconSize,
          height: props.iconSize,
          flexShrink: 0,
          tintColor: props.color,
        }}
      />
      <Text
        accessibilityElementsHidden={!props.expanded}
        style={{
          color: props.color,
          fontSize: props.textSize,
          fontFamily: props.fontFamily,
          numberOfLines: 1,
          textOverflow: "ellipsis",
          flex: 1,
          opacity: props.expanded ? 1 : 0,
        }}
      >
        {props.label}
      </Text>
    </View>
  );
}
