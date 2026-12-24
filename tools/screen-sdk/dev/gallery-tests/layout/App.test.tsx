import {open,expect,test,type App} from "nsh/test";
import {entries} from "./catalog";

const first="id:gallery-cinema", last="id:gallery-uhf";
const gallery="id:guide-gallery", builtin="id:gallery-builtin";
const toggle="id:guide-plugins", close="id:close";
const key="patina.guide-gallery.v1";

async function enter(width:number,height:number,factor:number,installed:boolean|"tv"=false){
  const app=await open("./App.tsx",{width,height,platform:"linux",clock:{time:0}});
  await app.press(installed==="tv" ? "id:tv" : installed ? "id:installed" : "id:empty");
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
    await app.press("id:gallery-confirm");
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

for (const [width,height,factor] of [[360,640,1.5],[1200,800,1],[800,400,1.5]] as const) {
  test(width+" installed actions and keyboard",async()=>{
    const app=await enter(width,height,factor,true);
    expect(visible(app,"id:news-rail",width,height)).toBe(true);
    expect(visible(app,"id:gallery-check",width,height)).toBe(true);
    for(const e of entries) {
      for(const action of ["update","remove"]){
        const id="id:gallery-"+action+"-"+e.id;
        expect(visible(app,id,width,height)).toBe(true);
        expect(app.accessibility(id)?.role).toBe("button");
        expect(app.accessibility(id)?.label).toContain(e.title);
      }
    }
    await app.keyboard.press("right");
    await app.keyboard.press("enter");
    await approve(app);
    expect(app.count("id:gallery-update-cinema")).toBe(0);
    expect(app.count("id:gallery-update-uhf")).toBe(1);
    expect(app.enabled(builtin)).toBe(false);
    await app.keyboard.press("enter");
    expect(app.storage()[key]).toBe("cinema");
    const remove = "id:gallery-remove-cinema";
    expect(app.accessibility(remove)?.label).toContain("restore Built-in");
    await app.keyboard.press("down");
    await app.keyboard.press("right");
    await app.keyboard.press("enter");
    await approve(app);
    expect(app.storage()[key]).toBe("builtin");
    expect(app.count(remove)).toBe(0);
  });
}

for (const id of ["cinema","uhf"]) {
  test("Enter returns to "+id+" after switching back to Built-in",async()=>{
    const app=await enter(1200,800,1);
    const row="id:gallery-"+id;
    if(id==="uhf") await app.keyboard.press("down");
    await app.keyboard.press("enter");
    await approve(app);
    expect(app.storage()[key]).toBe(id);
    expect(app.count("text:full-guide-bundled")).toBe(1);
    await app.keyboard.press("enter");
    expect(app.storage()[key]).toBe("builtin");
    expect(app.count("text:host-bundled")).toBe(1);
    expect(app.count(row+" >> text:Apply")).toBe(1);
    await app.keyboard.press("enter");
    expect(app.count("id:gallery-confirm")).toBe(0);
    expect(app.storage()[key]).toBe(id);
    expect(app.count(row+" >> text:Active")).toBe(1);
  });
}

test("both enabled entries apply and restore on compact portrait",async()=>{
 const app=await enter(390,740,1);
 for(const e of entries){
   const row="id:gallery-"+e.id;
   expect(visible(app,row,390,740)).toBe(true);
   await app.hover(row);
   await app.press(row);
   await app.press("id:gallery-confirm");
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

test("Tab moves from Cinema to its Update action",async()=>{
  const app=await enter(390,740,1,true);
  await app.keyboard.press("tab");
  await app.keyboard.press("enter");
  await approve(app);
  expect(app.count("id:gallery-update-cinema")).toBe(0);
  expect(app.count("id:gallery-remove-cinema")).toBe(1);
  expect(app.enabled(builtin)).toBe(false);
});

async function approve(app:App) {
  expect(app.count("id:gallery-cancel")).toBe(1);
  await app.keyboard.press("right");
  await app.keyboard.press("enter");
}

test("confirmation defaults to Cancel, returns focus and is discarded on leaving Settings",async()=>{
  const app=await enter(360,640,1.5,true);
  await app.keyboard.press("right");
  await app.keyboard.press("enter");
  expect(visible(app,"id:gallery-confirm",360,640)).toBe(true);
  expect(visible(app,"id:gallery-cancel",360,640)).toBe(true);
  await app.keyboard.press("enter");
  expect(app.count("id:gallery-update-cinema")).toBe(1);
  await app.keyboard.press("enter");
  expect(app.count("id:gallery-confirm")).toBe(1);
  await app.press(toggle);
  await app.press(toggle);
  expect(app.count("id:gallery-confirm")).toBe(0);
  expect(app.count("id:gallery-update-cinema")).toBe(1);
});

test("News in the rail is an independent opt-in setting with keyboard and pointer access",async()=>{
  const app=await enter(360,640,1.5);
  const toggleNews="id:news-rail";
  expect(visible(app,toggleNews,360,640)).toBe(true);
  expect(app.count("id:gallery-news")).toBe(0);
  expect(app.count(toggleNews+" >> text:Off")).toBe(1);
  await app.keyboard.press("down");
  await app.keyboard.press("down");
  await app.keyboard.press("enter");
  expect(app.count(toggleNews+" >> text:On")).toBe(1);
  expect(app.storage()["patina.news-rail.v1"]).toBe("on");
  expect(app.enabled(builtin)).toBe(false);
  await app.press(toggle);
  await app.press(toggle);
  expect(app.count(toggleNews+" >> text:On")).toBe(1);
  await app.press(toggleNews);
  expect(app.storage()["patina.news-rail.v1"]).toBe("off");
  expect(app.count(toggleNews+" >> text:Off")).toBe(1);
  expect(app.count(first+" >> text:Download & apply")).toBe(1);
});

for (const id of ["cinema","uhf"]) {
  test("remote returns to "+id+" after Built-in recovery",async()=>{
    const app=await enter(1280,720,1,"tv");
    if(id==="uhf") await app.keyboard.press("down");
    await app.keyboard.press("enter");
    expect(app.storage()[key]).toBe(id);
    expect(app.count("text:full-guide-bundled")).toBe(1);
    await app.clock!.runFor(1000);
    await app.waitFor("text:/Previous guide restored/");
    expect(app.count("text:host-bundled")).toBe(1);
    expect(app.enabled(builtin)).toBe(false);
    await app.keyboard.press("enter");
    expect(app.storage()[key]).toBe(id);
    expect(app.count("text:full-guide-bundled")).toBe(1);
    await app.keyboard.press("enter");
    expect(app.storage()[key]).toBe("builtin");
    expect(app.count("text:host-bundled")).toBe(1);
    await app.keyboard.press("enter");
    expect(app.storage()[key]).toBe(id);
  });
}

test("late Built-in recovery preserves a move to UHF",async()=>{
  const app=await enter(1280,720,1,"tv");
  await app.keyboard.press("enter");
  expect(app.storage()[key]).toBe("cinema");
  await app.keyboard.press("down");
  await app.clock!.runFor(1000);
  await app.waitFor("text:/Previous guide restored/");
  expect(app.storage()[key]).toBe("builtin");
  await app.keyboard.press("enter");
  expect(app.storage()[key]).toBe("uhf");
});
