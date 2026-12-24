import { expect, open, test } from "nsh/test";
test("live palette and mode changes stay in one mount",async()=>{
  const app = await open("./App.tsx",{clock:{time:0}});
  await app.waitFor("text:1/#000000/#ffdd00/#000000/8");
  await app.press("id:light");
  await app.waitFor("text:1/#ffffff/#000088/#ffffff/8");
  await app.press("id:extend");
  await app.waitFor("text:1/#ffffff/#000088/#ffffff/20");
  await app.press("id:replace");
  await app.waitFor("text:1/#000000/#ffdd00/#000000/12");
  await app.press("id:partial");
  await app.waitFor("text:1/#ffffff/#000088/#ffffff/8");
});

import type { Theme } from "./patina-sdk/theme";
const start = (reducedMotion=false)=>open("./App.tsx",{width:800,height:1000,reducedMotion,clock:{time:0}});
type App = Awaited<ReturnType<typeof start>>;
function read(app:App): Required<Theme> {
  return JSON.parse(app.texts().find(t=>t.startsWith("{"))!);
}
async function choose(app:App, id:string) {
  await app.press("id:"+id);
  expect(app.texts().some(t=>t.startsWith(id+"-"))).toBe(true);
  return read(app);
}
test("complete replacement is atomic across invalid tokens",async()=>{
  const app=await start();
  const dark=read(app);
  expect(ratio("#606060",dark.background)>=3).toBe(true);
  expect(ratio("#606060",dark.pressed)<3).toBe(true);
  const base=await choose(app,"light");
  for(const id of ["partial","unreadable","alpha","nan","tiny","dim","faint","transparent"]) {
    expect((await choose(app,"replace")).gap).toBe(12);
    expect(await choose(app,id)).toEqual(base);
  }
});
test("inheritance survives withdrawal, invalid overrides and identity-only changes",async()=>{
  const app=await start();
  const initial=await choose(app,"clone");
  expect(app.texts()).toContain("clone-same");
  const emphasis=await choose(app,"emphasis");
  expect(emphasis.accent).toBe("#FfA");
  expect(emphasis.onAccent).toBe("#000000");
  expect(emphasis.target).toBe(60);
  expect(emphasis.bodySize).toBe(18);
  expect(await choose(app,"remove")).toEqual(initial);
  expect(await choose(app,"invalid")).toEqual(initial);
  expect(await choose(app,"inherit")).toEqual(initial);
});
test("system reduced motion wins over opt-in duration",async()=>{
  for(const reduced of [false,true]){
    const app=await start(reduced);
    const t=await choose(app,"extend");
    expect(t.gap).toBe(20);
    expect(t.motionMs).toBe(reduced?0:180);
  }
});
function y(value:string){
  const digits=value.slice(1);
  const hex=digits.length===3?digits.split("").map(c=>c+c).join(""):digits;
  const channels=[0,2,4].map(i=>Number("0x"+hex.slice(i,i+2))/255)
    .map(x=>x>0.04045?Math.pow((x+0.055)/1.055,2.4):x/12.92);
  return channels[0]*0.2126+channels[1]*0.7152+channels[2]*0.0722+0.05;
}
function ratio(a:string,b:string){
  return Math.max(y(a)/y(b),y(b)/y(a));
}
test("legible type, warning and focus across states and damaged palettes",async()=>{
  const app=await start();
  for(const id of ["clone","light","bad","gray"]){
    const t=await choose(app,id);
    expect(ratio(t.accent,t.onAccent)>=4.5).toBe(true);
    for(const fill of [t.background,t.surface,t.hover,t.pressed]){
      for(const ink of [t.text,t.muted,t.danger]) expect(ratio(ink,fill)>=4.5).toBe(true);
      for(const mark of [t.border,t.accent,t.focusRing,t.playing,t.selected,t.live,t.nowIndicator]){
        expect(ratio(mark,fill)>=3).toBe(true);
      }
    }
    if(id==="clone"||id==="light") expect(new Set([t.background,t.surface,t.hover,t.pressed]).size).toBe(4);
  }
});
test("state marks follow the palette and accept legacy replacements",async()=>{
  const app=await start();
  const dark=read(app);
  const light=await choose(app,"light");
  for(const t of [dark,light]){
    expect(t.focusRing).toBe(t.accent);
    expect(t.playing).toBe(t.accent);
    expect(t.selected).toBe(t.text);
    expect(t.live).toBe(t.danger);
    expect(t.nowIndicator).toBe(t.accent);
  }
  expect(await choose(app,"legacy")).toEqual({...dark,gap:15});
  expect(await choose(app,"remove")).toEqual(light);
});
test("state overrides survive replacement and revalidate on palette changes",async()=>{
  const app=await start();
  const base=await choose(app,"light");
  const dark=await choose(app,"clone");
  const custom={...dark,focusRing:"#fff",playing:"#0ff",selected:"#ff0",live:"#f88",nowIndicator:"#afa"};
  expect(await choose(app,"marks")).toEqual(custom);
  const light=await choose(app,"light");
  expect(light).toEqual(base);
  expect(await choose(app,"clone")).toEqual(custom);
  await choose(app,"light");
  expect(await choose(app,"custom")).toEqual(custom);
});
