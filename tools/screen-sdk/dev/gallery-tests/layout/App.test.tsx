import {open,expect,test,type App} from "nsh/test";
import {entries} from "./catalog";

const first="id:gallery-cinema", last="id:gallery-uhf";
const gallery="id:guide-gallery", builtin="id:gallery-builtin";
const toggle="id:guide-plugins", close="id:close";
const key="patina.guide-gallery.v1";

async function enter(width:number,height:number,factor:number){
  const app=await open("./App.tsx",{width,height,platform:"linux",clock:{time:0}});
  await app.waitFor("text:ready");
  if(factor>1) await app.press("id:scale");
  await app.hover(toggle);
  await app.press(toggle);
  expect(entries.map(e => e.id).join(",")).toBe("cinema,uhf");
  for(const e of entries) expect(app.count("id:gallery-"+e.id+" >> text:"+e.title)).toBe(1);
  expect(app.enabled(builtin)).toBe(false);
  return app;
}

function visible(app:App,id:string,width:number,height:number){
  const box=app.layout(id);
  return !!box && !box.hidden && !box.clipped && box.x>=0 && box.y>=0 &&
    box.x+box.width<=width && box.y+box.height<=height;
}

for(const [width,height,factor] of [[1200,800,1],[390,740,1],[360,640,1.5],[800,400,1.5]] as const){
  test(width+"x"+height+" @"+factor+" pointer round trip",async()=>{
    const app=await enter(width,height,factor);
    expect(visible(app,first,width,height)).toBe(true);
    const fixed=app.layout(builtin)!.y;
    console.log(JSON.stringify({width,height,factor,close:app.layout(close),back:app.layout(toggle),
      first:app.layout(first),title:app.layout("text:Guide plugins"),footer:app.layout("id:settings-help")}));
    expect(visible(app,last,width,height)).toBe(true);
    expect(app.layout(builtin)!.y).toBe(fixed);
    await app.hover(last);
    await app.press(last);
    await app.waitFor("text:installed-uhf");
    expect(app.count(last+" >> text:Active")).toBe(1);
    expect(app.storage()[key]).toBe("uhf");
    expect(app.enabled(last)).toBe(false);
    await app.press(builtin);
    await app.waitFor("text:installed-builtin");
    expect(app.storage()[key]).toBe("builtin");
    await app.press(toggle);
    expect(app.count(gallery)).toBe(0);
    await app.press(toggle);
    expect(app.count(last+" >> text:Apply")).toBe(1);
  });
}

test("wide close callback",async()=>{
 const app=await enter(1200,800,1);
 await app.press(close);
 await app.waitFor("text:closed");
});

test("focus probe",async()=>{
 const app=await enter(1200,800,1);
 await app.hover(first);
 await app.keyboard.press("tab");
 await app.keyboard.press("down");
 await app.keyboard.press("enter");
 console.log(JSON.stringify({active:app.storage()[key]||"builtin",open:app.count(gallery),node:app.accessibility(first)}));
 expect(app.count(gallery)).toBe(1);
 expect(app.accessibility(first)?.role).toBe("button");
 expect(app.enabled(first)).toBe(true);
});


test("both enabled entries apply and restore on compact portrait",async()=>{
 const app=await enter(390,740,1);
 for(const e of entries){
   const row="id:gallery-"+e.id;
   expect(visible(app,row,390,740)).toBe(true);
   await app.hover(row);
   await app.press(row);
   await app.waitFor("text:installed-"+e.id);
   expect(app.storage()[key]).toBe(e.id);
   expect(app.count(row+" >> text:Active")).toBe(1);
   await app.press(builtin);
   await app.waitFor("text:installed-builtin");
   expect(app.storage()[key]).toBe("builtin");
 }
});
for(const [width,height,factor] of [[1200,800,1],[390,740,1],[360,640,1.5],[800,400,1.5]] as const){
 test(width+"x"+height+" strict header",async()=>{
   const app=await enter(width,height,factor);
   expect(visible(app,close,width,height)).toBe(true);
   expect(visible(app,toggle,width,height)).toBe(true);
   await app.press(close);
   await app.waitFor("text:closed");
 });
 test(width+"x"+height+" strict list",async()=>{
   const app=await enter(width,height,factor);
   expect(visible(app,first,width,height)).toBe(true);
   expect(visible(app,last,width,height)).toBe(true);
 });
}
