// Drive the real menu script with an in-memory DOM and out-of-order IPC replies.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import ts from "typescript";

const source = readFileSync(new URL("../src/panel.ts", import.meta.url), "utf8");
const { outputText } = ts.transpileModule(source, {
  compilerOptions: { target: ts.ScriptTarget.ES2021, module: ts.ModuleKind.CommonJS }
});
const flush = () => new Promise(resolve => setImmediate(resolve));
const state = ticket => ({
  ticket, dev: [], ready: true, zh: true, visible: true, bond: 33,
  sound: false, login: false, stage: 1, daily: 0, hatches: 0, neighbors: false, peers: []
});

function start({ stalledListeners = false } = {}) {
  const ready = [], controls = new Map(), listeners = {}, requests = [], acks = [], timers = [];
  let now = 1000;
  const events = () => {
    const handlers = new Map();
    return {
      addEventListener(type, fn) { handlers.set(type, fn); },
      dispatchEvent(e) { handlers.get(e.type)?.(e); }
    };
  };
  const element = () => ({
    children: [], dataset: {}, style: {}, hidden: false,
    setAttribute() {}, append(...xs) { this.children.push(...xs); },
    replaceChildren(...xs) { this.children = xs; }, querySelector: () => element()
  });
  function q(name) {
    if (!controls.has(name)) controls.set(name, element());
    return controls.get(name);
  }
  const document = {
    querySelector: q, createElement: element, documentElement: {},
    ...events(), hidden: true, hasFocus: () => false
  };
  const window = {
    ...events(), clearTimeout() {}, scrollTo() {},
    setTimeout(fn) { timers.push(fn); return timers.length; }
  };
  const ipc = {
    listen: async (name, fn) => {
      if (stalledListeners) return new Promise(() => {});
      listeners[name] = fn;
    },
    invoke(cmd, args) {
      if (cmd === "panel_rendered") {
        if(args.probe===0)ready.push(args.ticket);else acks.push(args.ticket);
        return Promise.resolve();
      }
      assert.equal(cmd, "panel_state");
      return new Promise(resolve => requests.push(resolve));
    }
  };
  runInNewContext(outputText, {
    exports: {}, require: () => ipc, document, window, Image: class {}, Date: { now: () => now }
  });
  const tick = ms => { now += ms; };
  const show = detail => window.dispatchEvent({ type: "kf-panel-show", detail });
  return { q, document, window, listeners, requests, acks, timers, tick, show, ready };
}

test("托盘预加载旧回包不能覆盖首次点击，重发不能重置已打开的成长页", async () => {
  const { q, document, listeners, requests, acks } = start();
  await flush();
  assert.equal(requests.length, 1);
  const open = ticket => listeners["panel-open"]({ payload: ticket });
  document.hidden = false;
  open(1);
  open(1);
  assert.equal(requests.length, 2);
  requests[1](state(1));
  await flush();
  q("#head").onclick();
  assert.equal(q("#home").hidden, true);
  requests[0]({ ...state(0), bond: 0 });
  open(1);
  await flush();
  assert.equal(q("#actions").children.length, 6);
  assert.match(q("#bond").textContent, /33/);
  assert.equal(q("#home").hidden, true);
  assert.deepEqual(acks, [1]);
  open(2);
  requests[2](state(2));
  await flush();
  open(1);
  assert.equal(q("#home").hidden, false);
  assert.deepEqual(acks, [1, 2]);
  assert.equal(requests.length, 3);
});

test("托盘隐藏预热不发点击回执，不轮询，不处理后台刷新", async () => {
  const { listeners, requests, acks, timers } = start();
  await flush();
  requests[0]({ ...state(0), ready: false });
  await flush();
  listeners["panel-refresh"]({});
  assert.deepEqual(acks, []);
  assert.deepEqual(timers, []);
  assert.equal(requests.length, 1);
});

test("闲置 29 分钟后监听丢失，已就绪面板靠重新可见或聚焦取得新票", async () => {
  const { q, document, window, requests, acks, tick } = start({ stalledListeners: true });
  await flush();
  assert.equal(requests.length, 1);
  requests[0](state(2));
  await flush();
  tick(29 * 60 * 1000);
  document.hidden = false;
  document.dispatchEvent({ type: "visibilitychange" });
  window.dispatchEvent({ type: "focus" });
  assert.equal(requests.length, 2);
  requests[1](state(3));
  await flush();
  assert.deepEqual(acks, [2, 3]);
  document.dispatchEvent({ type: "click", target: { closest: () => ({ dataset: { action: "more" } }) } });
  assert.equal(q("#title").textContent, "更多互动");
  tick(500);
  window.dispatchEvent({ type: "focus" });
  requests[2](state(3));
  await flush();
  assert.equal(q("#home").hidden, true);
  assert.equal(q("#title").textContent, "更多互动");
  assert.deepEqual(acks, [2, 3]);
  window.dispatchEvent({ type: "blur" });
  window.dispatchEvent({ type: "focus" });
  requests[3](state(4));
  await flush();
  assert.deepEqual(acks, [2, 3, 4]);
  assert.equal(q("#home").hidden, false);
});

test("原生 DOM 唤醒绕开卡住的请求，同票重试成功后忽略旧回包和重复事件", async () => {
  const { q, requests, acks, tick, show, listeners, document } = start();
  await flush();
  show(3);
  listeners["panel-open"]({ payload: 3 });
  assert.equal(requests.length, 2);
  tick(240);
  show(3);
  assert.equal(requests.length, 3);
  requests[2](state(3));
  await flush();
  document.dispatchEvent({ type: "click", target: { closest: () => ({ dataset: { action: "more" } }) } });
  requests[0](state(0));
  requests[1]({ ...state(3), bond: 0 });
  await flush();
  tick(1500);
  show(3);
  show(2);
  listeners["panel-open"]({ payload: 3 });
  assert.equal(q("#title").textContent, "更多互动");
  assert.equal(q("#home").hidden, true);
  assert.match(q("#bond").textContent, /33/);
  assert.deepEqual(acks, [3]);
  assert.equal(requests.length, 3);
});


test("预热完成单独回报，不占点击票据，聚焦事件不覆盖同一次打开",async()=>{
 const {requests,ready,acks,window,show}=start();
 await flush();
 requests[0](state(0)); await flush();
 assert.deepEqual(ready,[0]); assert.deepEqual(acks,[]);
 show(1); window.dispatchEvent({type:"focus"});
 assert.equal(requests.length,2); requests[1](state(1)); await flush();
 assert.deepEqual(ready,[0]); assert.deepEqual(acks,[1]);
});

test("备用菜单接管前的两次唤醒都能绕开悬挂请求，迟到的回包不会重画",async()=>{
  const {requests,ready,acks,tick,show,q}=start();
  await flush();
  requests[0](state(0)); await flush();
  show(9);tick(240);show(9);tick(270);show(9);
  assert.equal(requests.length,4);
  requests[3](state(9));await flush();
  requests[1]({...state(9),bond:1});
  requests[2]({...state(9),bond:2});await flush();
  assert.deepEqual(ready,[0]);assert.deepEqual(acks,[9]);
  assert.match(q("#bond").textContent,/33/);
});
