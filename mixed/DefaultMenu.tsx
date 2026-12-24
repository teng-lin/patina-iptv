import { Scroll, Text, View, type ViewRef } from "nsh";
import { PATINA_THEME } from "./DefaultTheme";

const FONT = "Roboto, sans-serif";
const SECONDARY = "#FFFFFFC4";
const DISABLED = "#FFFFFF66";

export interface DefaultMenuRow {
  well: string;
  evidence: string;
  tentative: boolean;
  isHeading: boolean;
  info: boolean;
  enabled: boolean;
  focused: boolean;
  hasCheckbox: boolean;
  checked: boolean;
  wraps: boolean;
  title: string;
  subtitle: string;
  onPress?: () => void;
  onContext?: () => void;
}

export interface DefaultMenuProps {
  game: boolean;
  league: string;
  gameState: string;
  score: string;
  backLabel: string;
  fixedHeading: string;
  scale: number;
  titleTextSize: number;
  sectionTextSize: number;
  itemTextSize: number;
  captionTextSize: number;
  altBg: string;
  accent: string;
  rows: readonly DefaultMenuRow[];
  onBack: () => void;
}

export interface DefaultDescriptionProps {
  title: string;
  subtitle: string;
  body: string;
  recordLabel: string;
  scale: number;
  titleTextSize: number;
  subtitleTextSize: number;
  bodyTextSize: number;
  buttonTextSize: number;
  panelBg: string;
  onRecord?: () => void;
}

function revealAfterLayout(vertical?: "center" | "nearest") {
  let node: ViewRef | null = null;
  return {
    ref: (current: ViewRef | null) => { node = current; },
    onLayout: () => {
      if (vertical && node) {
        node.reveal({ vertical, animated: false });
        node = null;
      }
    },
  };
}

function rowTextColor(row: DefaultMenuRow): string {
  if (row.focused) return PATINA_THEME.focusedText;
  if (row.isHeading || row.info) return SECONDARY;
  return row.enabled ? PATINA_THEME.listText : DISABLED;
}

function MenuRow(frame: DefaultMenuProps, row: DefaultMenuRow) {
  const label = row.subtitle ? `${row.title} · ${row.subtitle}` : row.title;
  const role = row.isHeading
    ? "header"
    : row.info
      ? "text"
      : row.hasCheckbox
        ? "checkbox"
        : "menuitem";
  const accessibilityState = row.hasCheckbox
    ? { selected: row.focused, checked: row.checked }
    : { selected: row.focused };
  const disabled = !row.isHeading && !row.info && !row.enabled;
  const reveal = revealAfterLayout(row.focused ? "center" : undefined);
  const titleColor = rowTextColor(row);
  const subtitleColor = row.focused ? PATINA_THEME.focusedText : SECONDARY;

  return (
    <View
      ref={reveal.ref}
      onLayout={reveal.onLayout}
      accessible
      role={role}
      accessibilityLabel={label}
      accessibilityState={accessibilityState}
      disabled={disabled}
      onPress={row.onPress}
      onLongPress={row.onContext}
      onContextMenu={row.onContext}
      style={{
        minHeight: Math.round((row.subtitle ? 60 : 48) * frame.scale),
        justifyContent: "center",
        paddingHorizontal: 12 * frame.scale,
        paddingVertical: row.wraps ? 5 * frame.scale : 0,
        borderRadius: 6,
        backgroundColor: row.focused ? PATINA_THEME.focusedCell : "transparent",
      }}
    >
      <View style={{ flexDirection: "row", alignItems: "center" }}>
        {row.hasCheckbox ? (
          <View
            style={{
              width: 20,
              height: 20,
              marginRight: 12 * frame.scale,
              borderRadius: 4,
              borderWidth: 1,
              borderColor: titleColor,
              alignItems: "center",
              justifyContent: "center",
              backgroundColor: row.checked ? frame.accent : "transparent",
            }}
          >
            <Text style={{ fontSize: 13 * frame.scale, color: PATINA_THEME.brightText }}>
              {row.checked ? "✓" : ""}
            </Text>
          </View>
        ) : null}
        <Text
          style={{
            flex: 1,
            minWidth: 0,
            fontFamily: FONT,
            fontSize: row.isHeading ? frame.sectionTextSize : frame.itemTextSize,
            color: titleColor,
            numberOfLines: row.wraps ? 0 : 1,
          }}
        >
          {row.title}
        </Text>
      </View>
      {row.subtitle ? (
        <Text
          style={{
            fontFamily: FONT,
            fontSize: frame.captionTextSize,
            color: subtitleColor,
            numberOfLines: 0,
          }}
        >
          {row.subtitle}
        </Text>
      ) : null}
    </View>
  );
}

// Sports-only layout. The caller owns eligibility, ordering, focus,
// score privacy and evidence. Never infer a channel action from its title.
function GameSheet(f:DefaultMenuProps) {
  const u=(n:number)=>Math.round(n*f.scale);
  const light="#F6FAFF", dim="#B3C5D2", blue="#9BD4FF";
  return <View testID="sports-game-sheet" style={{flex:1,minHeight:0,paddingHorizontal:u(7)}}>
    <View style={{flexDirection:"row",alignItems:"center",gap:u(10),paddingBottom:u(10)}}>
      <View testID="sports-sheet-back" accessible role="button" accessibilityLabel={f.backLabel}
        onPress={f.onBack} class="hover:bg-[#FFFFFF26]"
        style={{minHeight:44,minWidth:44,paddingHorizontal:u(12),borderRadius:u(10),backgroundColor:"#FFFFFF10",alignItems:"center",justifyContent:"center"}}>
        <Text style={{color:light,fontFamily:FONT,fontSize:f.itemTextSize,fontWeight:600}}>{"‹  "+f.backLabel}</Text>
      </View>
      <Text style={{flex:1,fontFamily:FONT,color:blue,fontSize:f.captionTextSize,fontWeight:700,textAlign:"right",numberOfLines:1}}>{f.league}</Text>
    </View>
    <View style={{padding:u(18),gap:u(9),borderRadius:u(16),backgroundColor:f.altBg,backgroundImage:"linear-gradient(to right, "+f.accent+"66, "+f.altBg+"00)"}}>
      <Text testID="menu-title" accessible role="header" accessibilityLabel={f.fixedHeading}
        style={{fontFamily:FONT,fontWeight:800,fontSize:Math.max(21,f.titleTextSize*1.2),letterSpacing:-.45,color:light,numberOfLines:3}}>{f.fixedHeading}</Text>
      {f.score?<Text style={{fontSize:f.titleTextSize,fontFamily:FONT,fontWeight:800,color:blue}}>{f.score}</Text>:null}
      {f.gameState?<Text style={{fontFamily:FONT,fontSize:f.captionTextSize,color:dim,numberOfLines:3}}>{f.gameState}</Text>:null}
    </View>
    <View testID="menu-scroll-viewport" style={{flex:1,minHeight:0,marginTop:u(10),overflow:"hidden"}}>
      <Scroll style={{flex:1}} scrollbar>
        <View style={{gap:u(6),paddingBottom:u(24)}}>
          {f.rows.map(r=>{
            const reveal=revealAfterLayout(r.focused?"center":undefined);
            const action=r.onPress&&r.enabled;
            const tone=r.tentative?"#FFD08D":"#85DEC7";
            if(r.isHeading || r.info) return <Text role={r.isHeading?"header":"text"}
              style={{fontFamily:FONT,fontSize:r.isHeading?f.sectionTextSize:f.captionTextSize,color:r.isHeading?light:dim,fontWeight:r.isHeading?700:400,marginTop:u(r.isHeading?12:2),marginBottom:u(4),paddingHorizontal:u(5),numberOfLines:0}}>{r.title}</Text>;
            return <View ref={reveal.ref} onLayout={reveal.onLayout} accessible role="menuitem"
              accessibilityLabel={[r.title,r.subtitle,r.evidence].filter(Boolean).join(" · ")}
              accessibilityState={{selected:r.focused}} disabled={!action}
              onPress={action?r.onPress:undefined} onLongPress={r.onContext} onContextMenu={r.onContext}
              class="hover:bg-[#FFFFFF22]"
              style={{minHeight:Math.max(48,u(54)),paddingHorizontal:u(14),paddingVertical:u(11),flexDirection:"row",gap:u(12),alignItems:"center",backgroundColor:r.focused?f.accent:"#FFFFFF0C",borderWidth:r.focused?2:1,borderColor:r.focused?blue:"#FFFFFF14",borderRadius:u(11)}}>
              {r.well?<View style={{paddingHorizontal:u(9),paddingVertical:u(6),borderRadius:u(6),backgroundColor:"#00000036"}}>
                <Text style={{fontFamily:FONT,fontSize:f.captionTextSize,fontWeight:700,color:blue}}>{r.well}</Text></View>:null}
              <View style={{flex:1,gap:u(4)}}>
                <Text style={{color:action?light:dim,fontFamily:FONT,fontWeight:600,fontSize:f.itemTextSize,numberOfLines:0}}>{r.title}</Text>
                {r.evidence?<Text style={{fontSize:f.captionTextSize,fontWeight:600,fontFamily:FONT,color:tone}}>{r.evidence}</Text>:null}
                {r.subtitle?<Text style={{color:dim,fontFamily:FONT,fontSize:f.captionTextSize,numberOfLines:0}}>{r.subtitle}</Text>:null}
              </View>
              {action?<Text style={{fontSize:u(25),color:r.focused?light:dim}}>›</Text>:null}
            </View>
          })}
        </View>
      </Scroll>
    </View>
  </View>
}

export function DefaultMenu(frame: DefaultMenuProps) {
  if (frame.game) return GameSheet(frame);
  return (
    <View style={{ flex: 1, minHeight: 0 }}>
      {frame.fixedHeading ? (
        <View
          style={{
            flexShrink: 0,
            paddingHorizontal: 12 * frame.scale,
            paddingVertical: 12 * frame.scale,
            backgroundColor: frame.altBg,
          }}
        >
          <Text
            testID="menu-title"
            role="header"
            accessibilityLabel={frame.fixedHeading}
            style={{
              fontFamily: FONT,
              fontSize: frame.titleTextSize,
              color: PATINA_THEME.listText,
              numberOfLines: 1,
            }}
          >
            {frame.fixedHeading}
          </Text>
        </View>
      ) : null}
      <View testID="menu-scroll-viewport" style={{ flex: 1, minHeight: 0, overflow: "hidden" }}>
        <Scroll style={{ flex: 1 }}>
          {frame.rows.map((row) => MenuRow(frame, row))}
        </Scroll>
      </View>
    </View>
  );
}

export function DefaultDescription(frame: DefaultDescriptionProps) {
  return (
    <View
      testID="tsx-description-card"
      style={{
        gap: 10,
        padding: 24,
        borderRadius: 12,
        backgroundColor: frame.panelBg,
      }}
    >
      <Text
        style={{
          fontFamily: FONT,
          fontWeight: "500",
          fontSize: frame.titleTextSize,
          color: PATINA_THEME.listText,
        }}
      >
        {frame.title}
      </Text>
      <Text
        style={{
          fontFamily: FONT,
          fontSize: frame.subtitleTextSize,
          color: SECONDARY,
        }}
      >
        {frame.subtitle}
      </Text>
      <Text
        style={{
          fontFamily: FONT,
          fontSize: frame.bodyTextSize,
          color: PATINA_THEME.listText,
        }}
      >
        {frame.body}
      </Text>
      {frame.onRecord ? (
        <View
          accessible
          role="button"
          accessibilityLabel={frame.recordLabel}
          onPress={frame.onRecord}
          style={{
            minHeight: Math.round(48 * frame.scale),
            paddingHorizontal: 20 * frame.scale,
            alignItems: "center",
            justifyContent: "center",
            borderRadius: 6,
            backgroundColor: PATINA_THEME.focusedCell,
          }}
        >
          <Text
            style={{
              fontFamily: FONT,
              fontWeight: "500",
              fontSize: frame.buttonTextSize,
              color: PATINA_THEME.focusedText,
            }}
          >
            {frame.recordLabel}
          </Text>
        </View>
      ) : null}
    </View>
  );
}
