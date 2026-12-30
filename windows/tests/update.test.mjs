import { test } from "node:test";
import assert from "node:assert/strict";
import { updateSession } from "../src/update.mjs";

const tick = () => new Promise(resolve => setImmediate(resolve));
function defer() {
  let resolve, reject;
  const promise = new Promise((a,b) => { resolve=a; reject=b; });
  return { promise, resolve, reject };
}
function harness(opts = {}) {
  const calls = [], events = [];
  const packageMock = {
    version:"2.1.3",
    download:async cb => { calls.push("download"); await opts.download?.(cb); },
    install:async () => { calls.push("install"); await opts.install?.(); },
    close:async () => { calls.push("close"); },
  };
  const session = updateSession({
    check:async () => { calls.push("check"); await opts.check?.(); return packageMock; },
    relaunch:async () => { calls.push("relaunch"); },
    progress:e => events.push(e),
    installing:() => calls.push("lock"),
    retryMs: opts.retryMs ?? 1
  });
  return { ...session, calls, events };
}

test("closing during lookup never starts the transfer", async () => {
  const lookup = defer(), s = harness({check:()=>lookup.promise});
  const result = s.run("2.1.3");
  assert.equal(s.cancel(),true);
  lookup.resolve();
  assert.equal(await result,"cancelled");
  assert.deepEqual(s.calls,["check","close"]);
});
for (const failed of [true,false]) {
  test("a cancelled transfer discards late "+(failed ? "errors" : "bytes")+" and progress", async () => {
    const transfer = defer();
    let callback;
    const s = harness({download: cb => { callback=cb;return transfer.promise; }});
    const result = s.run("2.1.3");
    await tick();
    callback({event:"Started",data:{contentLength:100}});
    callback({event:"Progress",data:{chunkLength:50}});
    assert.deepEqual(s.events.at(-1),{pct:50});
    assert.equal(s.cancel(),true);
    const other = harness();
    const next = other.run("2.1.3");
    callback({event:"Progress",data:{chunkLength:50}});
    if (failed) transfer.reject(new Error("late failure")); else transfer.resolve();
    assert.equal(await result,"cancelled");
    assert.equal(await next,"installed");
    assert.deepEqual(s.calls,["check","download","close"]);
    assert.deepEqual(s.events.at(-1),{pct:50});
    assert.deepEqual(other.calls,["check","download","lock","install","relaunch","close"]);
  });
}
test("closing during retry delay suppresses even the next check", async () => {
  const s = harness({ download:async () => {throw new Error("offline");},retryMs:60000 });
  const result=s.run();await tick();s.cancel();
  assert.equal(await result,"cancelled");
  assert.deepEqual(s.calls,["check","download","close"]);
});
test("failure retries only the download and ignores old progress", async () => {
  let stale;
  const s = harness({ download:async cb => {
    if (!stale) {stale=cb; throw new Error("offline");}
    stale({event:"Progress",data:{chunkLength:3}});
    cb({event:"Progress",data:{chunkLength:8}});
  }});
  assert.equal(await s.run(),"installed");
  assert.deepEqual(s.calls,["check","download","close","check","download","lock","install","relaunch","close"]);
  assert.deepEqual(s.events,[{pct:-1},{pct:-1},{pct:-1,mb:8}]);
});
test("installation cannot be cancelled or launched twice", async () => {
  const install = defer(), s = harness({install:()=>install.promise});
  const result = s.run();await tick();
  assert.equal(s.cancel(),false);
  await s.run();
  install.reject(new Error("denied"));
  assert.equal(await result,"failed");
  assert.deepEqual(s.calls,["check","download","lock","install","close"]);
});
test("the release shown to the user must match", async () => {
  const s = harness();
  assert.equal(await s.run("7.0"),"failed");
  assert.deepEqual(s.calls,["check","close","check","close"]);
});

test("actual dialog handles Cancel, Alt+F4, stale events and the final installation lock", async () => {
  const { readFileSync } = await import("node:fs");
  const html = readFileSync(new URL("../update.html",import.meta.url),"utf8");
  const script = html.split('<script type="module">')[1].split('</script>')[0]
    .replace(/^\s*import\b.*$/gm,"").replaceAll("import.meta.env.BASE_URL",'"/"');
  const handlers = {}, elements = new Map(), requests = [];
  let hidden = 0, installed = 0, restarted = 0, close;
  class Element {
    children = []; dataset = {}; style = {}; classList = {toggle() {}};
    setAttribute(key, value) { this[key] = value; }
    removeAttribute(key) { delete this[key]; }
    append(...children) { this.children.push(...children); }
    replaceChildren(...children) { this.children = children; }
    querySelector(selector) { return selector === ".win-close" ? get("close") : this.children.at(-1); }
    focus() {}
  }
  const get = key => {
    if (!elements.has(key)) elements.set(key, new Element());
    return elements.get(key);
  };
  get("m").parentElement = new Element();
  get("progress").firstElementChild = new Element();
  const win = {
    async onCloseRequested(fn) { close = fn; },
    async hide() { ++hidden; },
    async setTitle() {}
  };
  const installer = defer();
  const context = {
    window:{ __TAURI_INTERNALS__: {} },getCurrentWindow:()=>win, navigator:{ language:"en" },
    document:{ documentElement:{}, body:new Element(), getElementById:get, querySelector:()=>get("progress"),
      createElement:()=>new Element(), createElementNS:()=>new Element(),addEventListener(){},hidden:true },
    matchMedia:()=>({matches:true,addEventListener(){}}), location:{ search:"?t=about&view=first" },
    stagePlayer:()=>()=>{}, mountWindowBar:opts=>({update(){},close:opts.onClose}),
    listen:async (event,fn)=>{ handlers[event]=fn; },emitTo:async()=>{},emit:async()=>{},
    check:async()=>({
      version:"2.1.3", async download(onEvent) { const d=defer(); requests.push({...d,onEvent}); await d.promise; },
      async install(){ installed++; await installer.promise; }, async close(){}
    }),
    updateSession,relaunch:async()=>{restarted++;}
  };
  const AsyncFunction = Object.getPrototypeOf(async()=>{}).constructor;
  await new AsyncFunction(...Object.keys(context),script)(...Object.values(context));
  const show = async id => {
    handlers["update-view"]({payload:{qs:"t=install&latest=2.1.3&lang=en&auto=1&view="+id}});
    handlers["update-shown"]({payload:id});
    await tick();
  };
  await show("one");
  await get("b").children.at(-1).onclick();
  assert.equal(hidden,1);
  await show("two");
  requests[0].onEvent({event:"Progress",data:{chunkLength:1000000}});
  requests[0].resolve();
  await tick();
  assert.equal(get("value").textContent,"");
  close({preventDefault(){}});
  assert.equal(hidden,2);
  requests[1].resolve();
  await tick();
  assert.equal(installed,0);
  await show("three");
  requests[2].resolve();
  await tick();
  assert.equal(installed,1);
  assert.equal(get("close").disabled,true);
  assert.equal(get("b").children.length,0);
  close({preventDefault(){}});
  assert.equal(hidden,2);
  installer.reject(new Error("installer unavailable"));
  await tick();
  assert.equal(restarted,0);
  assert.equal(context.document.body.dataset.mode,"failed");
  assert.equal(get("close").disabled,false);
});
