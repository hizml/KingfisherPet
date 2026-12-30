// Exercise the actual settings script and async close flow. No browser, files
// or network are used by the form. IPC replies are controlled by each test.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";

const script = readFileSync(new URL("../settings.html", import.meta.url), "utf8")
  .split('<script type="module">')[1].split("</script>")[0]
  .replace(/^\s*import .*?;\s*$/gm, "").replaceAll("import.meta.env.BASE_URL", '"/"');
const drain = () => new Promise(resolve => setImmediate(resolve));
const defaults = () => ({
  activity:.5, speed:1, sound:true, peck:true, lan_duet:true, lang:"zh", zh:true,
  weather:{on:false, city:"北京", provider:"open-meteo", key:"", host:"devapi.qweather.com"}
});
async function start() {
  const events = {}, nodes = new Map(), records = [], pending = [];
  let ticket = 1, close;
  class Element {
    value = ""; children = []; dataset = {}; style = {setProperty(){}};
    classList = {add(){},remove(){}};
    constructor(id) { this.id = id; }
    setAttribute(k,v){ this[k]=v; }
    getAttribute(k){return this[k];}
    append(...items){this.children.push(...items);}
    replaceChildren(...items){this.children=items;}
    contains(){return false;}
    focus(){}
    blur(){}
  }
  const get = id => {
    if(!nodes.has(id))nodes.set(id,new Element(id));
    return nodes.get(id);
  };
  const tabs = ["daily","weather","neighbors"].map(k=>{
    const el=get(k+"Tab");el["aria-controls"]=k;return el;
  });
  get("preferences").disabled = true;
  const context = {
    window:{__TAURI_INTERNALS__:{}, addEventListener(name,fn){ events[name]=fn; }},
    getCurrentWindow:()=>({
      async onCloseRequested(fn){ events.close=fn; },
      async onFocusChanged(fn){ events.focus=fn; },
      async setTitle(){}
    }),
    mountWindowBar:opts=>{close=opts.onClose;return {update(){},close};},
    document: {documentElement:{},getElementById:get,querySelector:get,createElement:()=>new Element(),
      querySelectorAll: q=>q===".tabrow button"?tabs:[]},
    Audio:class {pause(){}}, navigator:{language:"zh-CN"}, location:{hash:""},
    HTMLInputElement:Element, setTimeout,clearTimeout,
    listen:async (name,fn)=>{events[name]=fn;},
    invoke:async (cmd,args) => {
      records.push({cmd,args,disabled:get("preferences").disabled});
      if (cmd==="settings_get") return {...defaults(), openTicket:ticket};
      if (cmd==="settings_set" || cmd==="lan_config")
        return new Promise((resolve,reject)=>pending.push({resolve,reject}));
      if (cmd==="lan_peers") return [];
      if (!["settings_ready","settings_hide","settings_quit_result"].includes(cmd)) throw Error(cmd);
    }
  };
  runInNewContext(script,context);
  await drain();
  const calls = cmd => records.filter(r=>r.cmd===cmd);
  return {get,events,pending,calls,close,reopen:()=>events["settings-open"]({payload:++ticket})};
}

test("设置只有在控件可用后才回报，隐藏后即使没收到焦点变化也能再次启用",async()=>{
  const {get,calls,close,reopen}=await start();
  assert.deepEqual(calls("settings_ready").map(r=>[r.args.ticket,r.disabled]),[[1,false]]);
  await close();
  assert.equal(calls("settings_hide").length,1);
  assert.equal(get("preferences").disabled,true);
  reopen();await drain();
  assert.equal(get("preferences").disabled,false);
  assert.deepEqual(calls("settings_ready").map(r=>r.args.ticket),[1,2]);
});

test("关窗会提交未失焦的文字和防抖滑杆，先等两次写入，再允许隐藏", async()=>{
  const {get,calls,pending,close}=await start();
  get("wxCity").value="成都";get("wxCity").oninput();
  get("act").value=".85";get("act").oninput();
  const closing=close();await drain();
  assert.equal(calls("settings_hide").length,0);
  assert.equal(calls("settings_set")[0].args.value,"成都");
  pending.shift().resolve(defaults());await drain();
  assert.equal(calls("settings_hide").length,0);
  assert.equal(calls("settings_set")[1].args.value,".85");
  pending.shift().resolve(defaults());await closing;
  assert.equal(calls("settings_hide").length,1);
});

test("写入失败保留草稿，切回时不覆盖未保存的值，重试完成后才允许关闭", async()=>{
  const {get,events,calls,pending,close}=await start();
  get("wxCity").value="杭州";get("wxCity").oninput();
  const closing=close();await drain();
  pending.shift().reject(Error("disk full"));await closing;
  assert.equal(get("preferences").disabled,false);
  assert.equal(get("saveError").hidden,false);
  events.focus({payload:true});await drain();
  assert.equal(get("wxCity").value,"杭州");
  assert.equal(calls("settings_hide").length,0);
  const retry=get("retry").onclick();await drain();
  const closingAgain=close();await drain();
  assert.equal(calls("settings_hide").length,0);
  assert.equal(calls("settings_set")[1].args.value,"杭州");
  pending.shift().resolve({...defaults(),weather:{city:"杭州"}});
  await Promise.all([retry,closingAgain]);
  assert.equal(get("saveError").hidden,true);
  assert.equal(calls("settings_hide").length,1);
});

test("局域网保存失败不能被别的设置成功覆盖", async()=>{
  const {get,calls,pending,close}=await start();
  get("lanOn").checked=true; get("lanOn").onchange();
  get("peck").checked=false;get("peck").onchange();
  const closing=close();await drain();
  pending.shift().reject(Error("access denied"));await drain();
  pending.shift().resolve(defaults());await closing;
  assert.equal(calls("settings_hide").length,0);
  assert.equal(get("saveError").hidden,false);
});

test("同一控件快速改两次，先前的失败不会覆盖新值或触发过期重试", async()=>{
  const {get,calls,pending,close}=await start();
  get("peck").checked=false;get("peck").onchange();
  get("peck").checked=true;get("peck").onchange();
  const closing=close();await drain();
  pending.shift().reject(Error("busy"));await drain();
  pending.shift().resolve(defaults());await closing;
  assert.equal(calls("settings_hide").length,1);
  assert.equal(calls("settings_set").at(-1).args.value,"true");
});

test("退出程序也会提交输入和滑杆，最后一笔保存前不能批准退出",async()=>{
  const {get,events,calls,pending}=await start();
  get("wxCity").value="扬州";get("wxCity").oninput();
  get("spd").value="1.35";get("spd").oninput();
  events["settings-quit"]({payload:1});
  events["settings-quit"]({payload:1});
  events.focus({payload:true});await drain();
  assert.equal(calls("settings_quit_result").length,0);
  assert.equal(get("preferences").disabled,true);
  pending.shift().resolve(defaults());await drain();
  assert.equal(calls("settings_quit_result").length,0);
  pending.shift().resolve(defaults());await drain();
  assert.equal(calls("settings_hide").length,0);
  assert.deepEqual(calls("settings_quit_result").map(r=>[r.args.request,r.args.saved]),[[1,true]]);
});

test("保存失败须提示，取消退出后保留原值且可以重新保存",async()=>{
  const {get,events,calls,pending}=await start();
  get("wxCity").value="广州";get("wxCity").oninput();
  events["settings-quit"]({payload:1});await drain();
  pending.shift().reject(Error("read only"));await drain();
  assert.equal(calls("settings_quit_result")[0].args.saved,false);
  events["settings-quit-cancel"]({payload:1});
  events["settings-open"]({payload:2});await drain();
  assert.equal(get("preferences").disabled,false);
  assert.equal(get("wxCity").value,"广州");
  const retry=get("retry").onclick();await drain();
  pending.shift().resolve({...defaults(),weather:{city:"广州"}});
  await retry;
  events["settings-quit"]({payload:2});await drain();
  assert.deepEqual(calls("settings_quit_result").map(r=>[r.args.request,r.args.saved]),[[1,false],[2,true]]);
});

test("响应超时取消退出，延迟提交与重复消息都无权关闭窗口",async()=>{
  const {get,events,calls,pending}=await start();
  get("wxCity").value="大连";get("wxCity").oninput();
  events["settings-quit"]({payload:1});await drain();
  events["settings-quit-cancel"]({payload:1});
  events["settings-quit"]({payload:1});await drain();
  assert.equal(get("preferences").disabled,false);
  pending.shift().resolve(defaults());await drain();
  assert.equal(calls("settings_quit_result").length,0);
  assert.equal(calls("settings_hide").length,0);
});
