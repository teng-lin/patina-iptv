import { computed, mount, signal, Text, View } from "nsh";
import { createTheme, Button, Card, ChannelTile, Dialog, Drawer, type Theme } from "patina-sdk";

const dark: Theme = {
  background:"#080808", text:"#FFFFFF", muted:"#CCCCCC", accent:"#FFD900", onAccent:"#080808",
  surface:"#181818", border:"#ADADAD", hover:"#333333", pressed:"#494949", danger:"#FF8888",
  radius:8, gap:6, inset:10, target:48, bodySize:16, titleSize:20, motionMs:0,
};
const light: Theme = {
  ...dark, background:"#FFFFFF", surface:"#EEEEEE", text:"#080808", muted:"#444444",
  accent:"#2337AA", onAccent:"#FFFFFF", border:"#505050", danger:"#751515", hover:"#DDDDDD", pressed:"#CCCCCC", target:52, radius:4,
};

function Example() {
  const mode = signal("old"), palette = signal(dark), focused = signal(false), active = signal(false);
  const theme = createTheme(palette, () => ({ mode:"extend", tokens:palette() }));
  const playing = signal(true);
  const log = signal("_");
  const emit = (message: string) => () => log.set(log() + message);
  function offers(id: string) {
    const first = emit("A-" + id), second = emit("B-" + id);
    return () => mode() === "off" ? undefined : mode() === "old" ? first : second;
  }
  const button = offers("button"), card = offers("card"), station = offers("station");
  const dismissDrawer = offers("drawer-close"), dismissDialog = offers("dialog-close");
  const label = () => mode() === "off" ? "Unavailable" : "Shared";
  const close = emit("C");
  const mounted = computed(() => mode() !== "away");
  return (
    <View style={{ flex:1 }}>
      <Text>{log()}</Text>
      <View style={{flexDirection:"row",height:40}}>
        {["old","new","off","away"].map(id =>
          <View focusable={false} testID={id} onPress={()=>mode.set(id)} style={{width:54}}><Text>{id}</Text></View>
        )}
        <View focusable={false} testID="light" onPress={()=>palette.set(light)}><Text>Light</Text></View>
        <View focusable={false} testID="focus" onPress={()=>focused.set(!focused())}><Text>Focus</Text></View>
        <View focusable={false} testID="selected" onPress={()=>active.set(!active())}><Text>Selected</Text></View>
        <View focusable={false} testID="playing" onPress={()=>playing.set(!playing())}><Text>Play</Text></View>
      </View>
      <View testID="slot" style={{width:230,height:64}}>
        {mounted() ? <Button theme={theme} testID="button" command={button} label={label}
          focused={focused} selected={active}/> : null}
      </View>
      <View style={{height:72}}>
        <Card theme={theme} testID="card" label={()=>"Film"} command={card}>
          <Text>Decorative cover</Text>
        </Card>
      </View>
      <View style={{height:64}}>
        <ChannelTile theme={theme} testID="station" label={()=>playing() ? "En cours · Station" : "Station"}
          command={station} focused={focused} playing={playing} selected={active}>
          <Text testID="station-name">Station</Text>
        </ChannelTile>
      </View>
      <View style={{height:200}}>
        <Drawer theme={theme} testID="drawer" title={()=>"Channels"} close={dismissDrawer}>
          <View style={{height:48}}><Button theme={theme} label={()=>"Choose"} command={()=>close} testID="choose"/></View>
        </Drawer>
      </View>
      <Dialog theme={theme} testID="dialog" title={()=>"Clear list?"} close={dismissDialog} closeLabel={()=>"Cancel"}>
        <Text>Keep this list?</Text>
      </Dialog>
    </View>
  );
}
mount(Example);
