// 局域网小鸟(v1.7.0 串门批):mdns-sd 发现 + TCP 换行 JSON 协议
// (HELLO/PING/PONG/PEEP/VISIT/FISH/BUSY/BYE)。对称 macOS LanBirds.swift。
// 隐私红线:广播仅昵称+主题(不含主机名/IP);协议编解码与判定在 kf-core。
//
// v1.7.18 重构(CODE_REVIEW-2026-09-17 R2-R6/M16-M18):
// - STATE 锁内绝不做网络 IO(此前回敬 HELLO 同线程重锁=死锁;持锁写 TCP=坏邻居全局冻结)
// - lan_start 先 bind/注册全部成功再置位(此前失败残留 running=true=永久假启动)
// - lan_stop 完整回收:广播 BYE→逐 peer shutdown→关 listener/daemon;心跳线程按代际退出
// - 主动连接立即发 HELLO(此前从不发,对端无法登记=Win↔Win/Win↔Mac 永远配不上对)
// - 行长上限在读层强制(整行读入后再查=马后炮,无换行垃圾流可撑爆内存)
// - 外连 connect 2s 超时;全部连接写超时 3s(发送阻塞不再无限期)
// - 多网卡主机排除虚拟网卡跑 mDNS(WSL/Hyper-V 内部交换机抢组播源地址时,
//   RFC 6762 接收端按异网段源丢包 → 双端互不可见;测试机 六网卡实锤)
use mdns_sd::{IfKind, ServiceDaemon, ServiceEvent, ServiceInfo};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::AppHandle;
use std::net::IpAddr;
// 协议编解码、主机名派生、令牌判定、机器指纹都在 kf-core(两端共用同一份);这里只管传输(mDNS 发现 + TCP)
use kf_core::lan::{clean_theme as clean_lan_theme, hostname_from_mid, machine_hash, token_ok as lan_token_ok,
                   LAN_MAX_LINE as MAX_LINE, LAN_PROTO_V as PROTO_V};

const SERVICE_TYPE: &str = "_kingfisherpet._tcp.local.";
const HEARTBEAT_MS: u64 = 5_000;
const PEER_TIMEOUT_SECS: u64 = 10;
const WRITE_TIMEOUT: Duration = Duration::from_secs(3);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);

// mDNS 同一服务可以同时返回实体网卡、隧道和无作用域的 IPv6 链路本地地址。
// 不依赖 HashSet 的迭代顺序。跳过本机与不可拨号地址，优先尝试局域网 IPv4。
fn candidates(ips: impl IntoIterator<Item = IpAddr>) -> Vec<IpAddr> {
    let mut ips: Vec<_> = ips.into_iter().filter(|a| {
        if a.is_unspecified() || a.is_loopback() || a.is_multicast() { return false; }
        match a {
            IpAddr::V4(ip) => !ip.is_broadcast() && ip.octets()[0] != 0,
            IpAddr::V6(ip) => !ip.is_unicast_link_local() && ip.to_ipv4_mapped().is_none(),
        }
    }).collect();
    ips.sort_unstable_by_key(|ip| (match ip {
        IpAddr::V4(v) if v.is_private() => 0,
        IpAddr::V4(_) => 1,
        IpAddr::V6(_) => 2,
    }, *ip));
    ips.dedup();
    ips
}


// A resolver may emit only one ServiceResolved for the lifetime of an
// advertisement. Do not require an mDNS change after a brief TCP outage.
// All retries stay on the one browse thread and are dropped with its generation.
const RETRY_AFTER: [u64; 3] = [3, 8, 20];
const RETRY_LIMIT: usize = 32;
const RETRY_MAX_LATENESS: Duration = Duration::from_secs(30);
type RetryTime = std::time::Instant;

struct Retry {
    info: ServiceInfo,
    at: RetryTime,
    attempt: usize,
}

#[derive(Default)]
struct DialRetries(HashMap<String, Retry>);

impl DialRetries {
    fn schedule(&mut self, info: ServiceInfo, attempt: usize, now: RetryTime) {
        let Some(&seconds) = RETRY_AFTER.get(attempt) else { return };
        let key = info.get_fullname().to_owned();
        if self.0.len() < RETRY_LIMIT || self.0.contains_key(&key) {
            self.0.insert(key, Retry { info, at: now + Duration::from_secs(seconds), attempt: attempt + 1 });
        }
    }

    // Repeated announcements for an unchanged endpoint must not restart the
    // countdown. A new port or address list supersedes an obsolete retry.
    fn accept(&mut self, info: &ServiceInfo, now: RetryTime) -> bool {
        let key = info.get_fullname();
        if let Some(old) = self.0.get(key) {
            if now.saturating_duration_since(old.at) <= RETRY_MAX_LATENESS
                && old.info.get_port() == info.get_port() && old.info.get_addresses() == info.get_addresses() {
                return false;
            }
            self.0.remove(key);
        }
        true
    }

    fn next(&self) -> Option<RetryTime> {
        self.0.values().map(|r| r.at).min()
    }

    fn due(&mut self, now: RetryTime) -> Option<Retry> {
        loop {
            let (name, r) = self.0.iter().min_by_key(|(_, r)| r.at)?;
            if r.at > now { return None }
            let key = name.clone();
            let item = self.0.remove(&key)?;
            // Never dial from an old announcement after a long suspend.
            if now.duration_since(item.at) <= RETRY_MAX_LATENESS { return Some(item) }
        }
    }
}

fn prepare_stream(stream: &TcpStream) -> std::io::Result<()> {
    // Winsock 的 accept 会继承监听端非阻塞模式；读线程使用阻塞式 read_until。
    stream.set_nonblocking(false)?;
    stream.set_write_timeout(Some(WRITE_TIMEOUT))?;
    stream.set_read_timeout(Some(Duration::from_secs(PEER_TIMEOUT_SECS + 5)))?;
    let _ = stream.set_nodelay(true);
    Ok(())
}

/// 本机身份(线程启动时定格;运行期不变)
#[derive(Clone)]
struct Ident {
    name: String,
    mid: String,
    theme: String,
    token: String,   // 机器令牌:所有出站消息携带(空=未生成,兼容旧配置)
}

struct LanState {
    my_name: String,
    my_mid: String,
    theme: String,
    my_token: String,
    /// 邻居名 → (写端, 最后收包时刻)。连接所有权:每条连接一个读线程。
    peers: HashMap<String, (Arc<Mutex<TcpStream>>, std::time::Instant)>,
    /// 邻居名 → 对方皮肤主题(HELLO 携带;串门访客穿对方皮肤——老板令)
    themes: HashMap<String, String>,
    daemon: Option<ServiceDaemon>,
    /// stop 用句柄(与 accept 线程共享同一底层 socket;accept 为非阻塞轮询,靠 running 退出)
    listener: Option<TcpListener>,
    /// 启动代际(单调递增):心跳线程不匹配即退出,防 stop 后快速重启出现双心跳
    generation: u64,
    running: bool,
}

static STATE: Mutex<Option<LanState>> = Mutex::new(None);
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// 服务是否仍在指定代际运行(工作线程的退出判据)
fn lan_running(gen: u64) -> bool {
    match STATE.lock() {
        Ok(g) => match g.as_ref() {
            Some(st) => st.running && st.generation == gen,
            None => false,
        },
        Err(_) => false,
    }
}

/// 身份快照(锁内取,锁外用;调用方必须不持有 STATE)
fn ident() -> Ident {
    let g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    match g.as_ref() {
        Some(st) => Ident { name: st.my_name.clone(), mid: st.my_mid.clone(), theme: st.theme.clone(),
                            token: st.my_token.clone() },
        None => Ident { name: String::new(), mid: String::new(), theme: String::new(), token: String::new() },
    }
}

/// 邻居事件交给壳:配对状态进托盘,对唱 / 串门 / 送鱼报给脑。`theme` 只在 VISIT 上带(访客穿对方皮肤,老板令)。
/// (以前叫 emit_event——那时是发给页面里的 lansvc 去处理;页面只剩渲染器之后,这里不再发任何事件)
fn to_shell(app: &AppHandle, kind: &str, name: &str, theme: Option<&str>) {
    crate::on_lan_event(app, kind, name, theme);
}

/// 组一行并写 socket。纪律:只准在**不持有 STATE 锁**的上下文调用(身份由调用方传入)
fn send_line(stream: &Arc<Mutex<TcpStream>>, t: &str, id: &Ident) -> bool {
    let mut obj = serde_json::json!({ "t": t, "v": PROTO_V, "name": id.name });
    if t == "HELLO" {
        obj["theme"] = serde_json::json!(id.theme);
        obj["mid"] = serde_json::json!(id.mid);
    }
    if !id.token.is_empty() {
        obj["token"] = serde_json::json!(id.token);   // 身份令牌:接收端比对(假冒代号即丢)
    }
    let s = obj.to_string();
    if s.len() + 1 > MAX_LINE { return false; }
    stream.lock().is_ok_and(|mut g| writeln!(g, "{s}").is_ok())
}

#[derive(Debug, PartialEq)]
enum Hello { Ignore, Reject, Register { reply: bool } }

fn first_hello(expected: Option<&str>, known: Option<&str>, name: &str) -> Hello {
    if known.is_some() { return Hello::Ignore; }
    if name.is_empty() || name.chars().any(char::is_control) || expected.is_some_and(|n| name != n) {
        return Hello::Reject;
    }
    Hello::Register { reply: expected.is_none() }
}

fn eligible_target(name: &str, wanted: Option<&str>, allowed: &[String], inbound: &[String]) -> bool {
    wanted.is_none_or(|target|target==name)
        && allowed.iter().any(|n| n==name) && inbound.iter().any(|n| n==name)
}

#[cfg(test)]
mod handshake_tests {
    use super::*;
    #[test]
    fn hello_reply_is_only_for_first_inbound_greeting() {
        assert_eq!(first_hello(None,None,"A"),Hello::Register{reply:true});
        assert_eq!(first_hello(Some("A"),None,"A"),Hello::Register{reply:false});
        assert_eq!(first_hello(Some("A"),None,"B"),Hello::Reject);
        for expected in [None,Some("A")] {
            assert_eq!(first_hello(expected,Some("A"),"A"),Hello::Ignore);
            assert_eq!(first_hello(expected,Some("A"),"B"),Hello::Ignore);
        }
    }
    #[test]
    fn lost_target_never_redirects_to_another_paired_peer() {
        let allowed = ["A".to_string(),"B".to_string()];
        assert!(eligible_target("A",Some("A"),&allowed,&allowed));
        assert!(!eligible_target("B",Some("A"),&allowed,&allowed));
        assert!(!eligible_target("B",Some("B"),&allowed,&allowed[..1]));
        assert!(!eligible_target("A",Some("A"),&[],&allowed));
    }
}

/// 处理一行:登记 / 心跳 / 交给壳(配对与演出由壳和脑裁决)。
/// 锁内只算不发:所有 send_line 都在 STATE 锁释放之后(评审 R2/R5 的核心修复)
fn handle_line(app: &AppHandle, line: &str, stream: &Arc<Mutex<TcpStream>>, peer_of_conn: &mut Option<String>, expected: Option<&str>, generation: u64) {
    let line = line.trim_end();
    if line.len() > MAX_LINE { return; }
    let obj: serde_json::Value = match serde_json::from_str(line) { Ok(o) => o, Err(_) => return };
    if obj["v"].as_i64() != Some(PROTO_V) { return; }
    let t = match obj["t"].as_str() { Some(s) => s.to_string(), None => return };
    let name = obj["name"].as_str().unwrap_or("").to_string();

    let token = obj["token"].as_str().unwrap_or("").to_string();

    if t == "HELLO" {
        let reply = match first_hello(expected,peer_of_conn.as_deref(),&name) {
            Hello::Ignore => return,
            Hello::Reject => { let _ = stream.lock().map(|c| c.shutdown(Shutdown::Both)); return; }
            Hello::Register {reply} => reply,
        };
        if !lan_token_ok(crate::lan_token_of(&name).as_deref(),&token) {
            let _ = stream.lock().map(|c| c.shutdown(Shutdown::Both));
            return;
        }
        let mid = obj["mid"].as_str().unwrap_or("");
        let mut same_machine = false;
        {
            let mut g = match STATE.lock() { Ok(g) => g, Err(_) => return };
            let Some(st) = g.as_mut() else { return };
            if !st.running || st.generation!=generation {return;}
            if !mid.is_empty() && mid == st.my_mid {
                same_machine = true;   // 同机实例:回 BYE 断开(老板红线)
            } else if name.is_empty() || name == st.my_name {
                return;
            } else {
                if st.peers.contains_key(&name) {return;}
                st.peers.entry(name.clone()).or_insert_with(|| (stream.clone(), std::time::Instant::now()));
                let th = obj["theme"].as_str().unwrap_or("").chars().take(32).collect::<String>();
                if !th.is_empty() { st.themes.insert(name.clone(), th); }   // 记住对方皮肤(串门访客要用)
            }
        }
        let id = ident();
        if same_machine {
            crate::kflog::kflog(&format!("lan: 同机实例({}),按协议断开", name));
            send_line(stream, "BYE", &id);
            let _ = stream.lock().map(|c| c.shutdown(Shutdown::Both));
            return;
        }
        *peer_of_conn = Some(name.clone());
        if reply { send_line(stream, "HELLO", &id); }
        let cfg = crate::lan_cfg_load();
        if cfg.allowed.contains(&name) {
            send_line(stream, "PAIR", &id);   // 双向配对状态同步:重连即补报「我允许了你」
        } else if cfg.denied.contains(&name) {
            send_line(stream, "UNPAIR", &id);
        }
        crate::kflog::kflog(&format!("lan: 邻居上线 {}", name));
        to_shell(app, "peersChanged", &name, None);
        return;
    }
    // 非 HELLO:须已登记
    let Some(pname) = peer_of_conn.clone() else { return };
    {
        let mut g = match STATE.lock() { Ok(g) => g, Err(_) => return };
        let Some(st) = g.as_mut() else { return };
        if !st.running || st.generation!=generation {return;}
        let Some(p) = st.peers.get_mut(&pname) else {return};
        if !Arc::ptr_eq(&p.0,stream) {return;}
        p.1 = std::time::Instant::now();
    }
    let id = ident();
    match t.as_str() {
        "PING" => { send_line(stream, "PONG", &id); },
        "PONG" => {}
        // 双向配对状态同步:「对方端已允许了我」。令牌 first-wins 落账(已存不同令牌=疑似
        // 假冒抢注,整条丢弃);持久化进 lan_cfg.inbound 并广播给前端
        "PAIR" => {
            if !crate::lan_token_remember(&pname, &token) {
                crate::kflog::kflog(&format!("lan: PAIR 令牌不符({pname}),疑似假冒,已丢弃"));
                return;
            }
            crate::lan_pair_update(&pname, true);
            to_shell(app, "pair", &pname, None);
        }
        "UNPAIR" => {
            if !lan_token_ok(crate::lan_token_of(&pname).as_deref(), &token) {
                crate::kflog::kflog(&format!("lan: UNPAIR 令牌不符({pname}),疑似假冒,已丢弃"));
                return;
            }
            crate::lan_pair_update(&pname, false);
            to_shell(app, "pair", &pname, None);
        }
        "PEEP" | "VISIT" | "FISH" | "BYE" => {
            // 身份校验:已配对邻居必须带对令牌,否则视作假冒丢弃(代号本身不是身份)
            if !lan_token_ok(crate::lan_token_of(&pname).as_deref(), &token) {
                crate::kflog::kflog(&format!("lan: {} 令牌不符({pname}),疑似假冒,已丢弃", t));
                return;
            }
            // VISIT 附带对方皮肤主题:接收端访客演出穿对方皮肤(老板令)
            let vtheme = if t == "VISIT" {
                STATE.lock().ok()
                    .and_then(|g| g.as_ref().and_then(|st| st.themes.get(&pname).cloned()))
            } else { None };
            to_shell(app, &t.to_lowercase(), &pname, vtheme.as_deref())
        }
        _ => {}
    }
}

/// 连接读循环:按行喂 handle_line;连接断 → 邻居下线
fn reader_loop(app: AppHandle, stream: TcpStream, mark_name: Option<String>, id: Ident, generation: u64) {
    if let Err(e) = prepare_stream(&stream) {
        crate::kflog::kflog(&format!("lan: socket setup failed {:?}", e.kind()));
        return;
    }
    let stream = Arc::new(Mutex::new(stream));
    // Discovery gives us only an expected name. Do not publish a peer or
    // allow visits until the socket has introduced itself.
    let mut peer = None;
    if mark_name.is_some() && !send_line(&stream, "HELLO", &id) {
        crate::kflog::kflog("lan: outgoing HELLO write failed");
        return;
    }
    let clone = stream.lock().map(|g| g.try_clone()).ok().map(|r| r.ok()).flatten();
    let Some(read_side) = clone else { return };
    let mut reader = BufReader::new(read_side);
    let mut buf: Vec<u8> = Vec::new();
    loop {
        buf.clear();
        // 读层强制行长上限(M16:整行读入内存后再检查是马后炮,防无换行垃圾流撑爆内存)
        let n = {
            let mut limited = (&mut reader).take((MAX_LINE + 1) as u64);
            match limited.read_until(b'\n', &mut buf) {
                Ok(n) => n,
                Err(e) => {
                    crate::kflog::kflog(&format!("lan: read failed {:?} greeted={}", e.kind(), peer.is_some()));
                    break;
                }
            }
        };
        if n == 0 { break; }   // EOF
        if buf.len() > MAX_LINE {
            crate::kflog::kflog("lan: 超长行,断开该连接(防灌包)");
            break;
        }
        let line = String::from_utf8_lossy(&buf).into_owned();
        if !lan_running(generation) {break;}
        handle_line(&app, &line, &stream, &mut peer, mark_name.as_deref(), generation);
        if peer.is_none() {break;}
    }
    // 断开:清邻居(仅当映射还是这条连接,防误删新连接)
    if let Some(n) = &peer {
        {
            let mut g = match STATE.lock() { Ok(g) => g, Err(_) => return };
            if let Some(st) = g.as_mut() {
                let same = st.peers.get(n).map(|(s, _)| Arc::ptr_eq(s, &stream)).unwrap_or(false);
                if same { st.peers.remove(n); st.themes.remove(n); }
            }
        }
        to_shell(&app, "peersChanged", n, None);
    }
}

pub fn lan_start(app: AppHandle, name: String, theme: String) -> Result<(), String> {
    // 参数校验(评审建议:IPC 面不信任前端载荷)
    let name = name.trim().to_string();
    if name.is_empty() || name.len() > 64 || name.chars().any(|c| c.is_control()) {
        return Err(format!("lan: 非法代号(len={})", name.len()));
    }
    let theme = clean_lan_theme(&theme);
    {
        let g = STATE.lock().map_err(|e| e.to_string())?;
        if g.as_ref().map(|s| s.running).unwrap_or(false) { return Ok(()); }
    }
    // 资源先备齐,全部成功才置位(R3:此前先置 running=true,失败残留=之后 start 永远假成功)
    let listener = TcpListener::bind("0.0.0.0:0").map_err(|e| format!("bind: {e}"))?;
    listener.set_nonblocking(true).map_err(|e| format!("listener: {:?}", e.kind()))?;
    let listener_stop = listener.try_clone().map_err(|e| format!("listener clone: {e}"))?;
    let port = listener.local_addr().map_err(|e| format!("addr: {e}"))?.port();
    let daemon = ServiceDaemon::new().map_err(|e| format!("mdns: {e}"))?;
    // 多网卡防线:虚拟/隧道网卡不跑 mDNS(测试机 实锤:WSL vSwitch 抢组播源地址,
    // 源 IP 不在接收端网段 → RFC 6762 判火星包丢弃 → 双端互不可见)
    let virtuals = virtual_adapter_ipv4s();
    let excluded = virtuals.iter().filter(|ip| daemon.disable_interface(IfKind::Addr(IpAddr::V4(**ip))).is_ok()).count();
    crate::kflog::kflog(&format!("lan: excluded virtual interfaces {excluded}/{}", virtuals.len()));
    let svc = ServiceInfo::new(SERVICE_TYPE, &name, &lan_hostname(),
                               (), port, HashMap::<String, String>::new())
        .map_err(|e| format!("svc: {e}"))?
        .enable_addr_auto();
    daemon.register(svc).map_err(|e| format!("register: {e}"))?;

    let generation = 1 + GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let cfg = crate::lan_cfg_load();
    let id = Ident { name: name.clone(), mid: machine_id(), theme, token: cfg.my_token.clone() };
    let daemon2 = daemon.clone();   // browse 线程用(daemon 本体随后 move 进 STATE)
    {
        let mut g = STATE.lock().map_err(|e| e.to_string())?;
        if g.as_ref().map(|s| s.running).unwrap_or(false) {
            // 竞态:期间另一路已启动 → 拆掉自己这套资源返回
            drop(g);
            let _ = daemon.shutdown();
            return Ok(());
        }
        *g = Some(LanState { my_name: name.clone(), my_mid: id.mid.clone(), theme: id.theme.clone(),
                             my_token: id.token.clone(),
                             peers: HashMap::new(), themes: HashMap::new(), daemon: Some(daemon), listener: Some(listener_stop),
                             generation, running: true });
    }

    // 接入循环:非阻塞轮询(running 翻 false 后 50ms 内退出,不再泄漏线程)
    let app_accept = app.clone();
    let id_accept = id.clone();
    std::thread::spawn(move || {
        loop {
            match listener.accept() {
                Ok((c, _)) => {
                    if !lan_running(generation) { break; }
                    crate::kflog::kflog("lan: accepted TCP");
                    let app2 = app_accept.clone();
                    let id2 = id_accept.clone();
                    std::thread::spawn(move || reader_loop(app2, c, None, id2, generation));
                }
                Err(e) => {
                    if !lan_running(generation) { break; }
                    if e.kind() != std::io::ErrorKind::WouldBlock {
                        crate::kflog::kflog(&format!("lan: accept failed {:?}", e.kind()));
                        std::thread::sleep(Duration::from_secs(1));
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        }
    });

    // 浏览:发现名字 > 自己的邻居 → 主动连(避免双连接;macOS 同款规则)。
    // daemon.shutdown() 会关闭事件通道 → recv 返回 Err → 线程自退
    let my_name2 = name.clone();
    let app3 = app.clone();
    let id3 = id.clone();
    std::thread::spawn(move || {
        let receiver = match daemon2.browse(SERVICE_TYPE) { Ok(r) => r, Err(e) => {
            crate::kflog::kflog(&format!("lan: browse 失败: {e}")); return;
        } };
        let mut retry = DialRetries::default();
        while lan_running(generation) {
            // No periodic wake-up in the normal, connected case. Give queued
            // removal/refresh notifications precedence over a due timer.
            let (ev, attempt) = if let Some(at) = retry.next() {
                match receiver.recv_timeout(at.saturating_duration_since(RetryTime::now())) {
                    Ok(event) => (event, 0),
                    Err(_) if receiver.is_disconnected() => break,
                    Err(_) => {
                        let Some(r) = retry.due(RetryTime::now()) else { continue };
                        (ServiceEvent::ServiceResolved(r.info), r.attempt)
                    }
                }
            } else {
                match receiver.recv() { Ok(event) => (event, 0), Err(_) => break }
            };
            if let ServiceEvent::ServiceRemoved(_, name) = &ev {
                retry.0.remove(name);
            }
            if let ServiceEvent::ServiceResolved(info) = ev {
                if attempt == 0 && !retry.accept(&info, RetryTime::now()) { continue; }
                let peer = info.get_fullname().to_string();
                // full_name 形如 "翠鸟-XXXX._kingfisherpet._tcp.local";取实例名部分
                let short = peer.strip_suffix(SERVICE_TYPE).and_then(|s| s.strip_suffix('.')).unwrap_or("").to_string();
                let addrs = candidates(info.get_addresses().iter().copied());
                let v4 = addrs.iter().filter(|ip| ip.is_ipv4()).count();
                let role = if short == my_name2 { "self" } else if short > my_name2 { "dial" } else { "wait" };
                crate::kflog::kflog(&format!("lan: ServiceResolved role={role} v4={v4} v6={}", addrs.len()-v4));
                if short.is_empty() || short <= my_name2 { continue; }
                if addrs.is_empty() { continue; }
                {
                    let g = match STATE.lock() { Ok(g) => g, Err(_) => continue };
                    let Some(st) = g.as_ref() else { continue };
                    if st.peers.contains_key(&short) { continue; }
                }
                // 共用两秒预算，避免一张失效的虚拟网卡耗尽所有时间。只尝试解析出的地址。
                if attempt > 0 { crate::kflog::kflog(&format!("lan: retry round={attempt}")); }
                let mut connected = false;
                let deadline = std::time::Instant::now() + CONNECT_TIMEOUT;
                for (i, addr) in addrs.iter().enumerate() {
                    if !lan_running(generation) { return; }
                    let left = deadline.saturating_duration_since(std::time::Instant::now());
                    let limit = left / (addrs.len()-i) as u32;
                    if limit.is_zero() { break; }
                    let sa = std::net::SocketAddr::new(*addr, info.get_port());
                    let c = match TcpStream::connect_timeout(&sa, limit) {
                        Ok(c) => c,
                        Err(e) => {
                            crate::kflog::kflog(&format!("lan: connect attempt={} failed {:?}", i+1, e.kind()));
                            continue;
                        }
                    };
                    if !lan_running(generation) { return; }
                    let app4 = app3.clone();
                    let id4 = id3.clone();
                    crate::kflog::kflog(&format!("lan: connected attempt={}", i+1));
                    connected = true;
                    std::thread::spawn(move || reader_loop(app4, c, Some(short), id4, generation));
                    break;
                }
                if !connected && lan_running(generation) {
                    retry.schedule(info, attempt, RetryTime::now());
                }
            }
        }
    });

    // 心跳:5s PING 全员;10s 未收包判离线。代际不匹配即退出(防双心跳);
    // 目标先在锁内收集、锁外发送(评审 R5:绝不持锁写 socket)
    let app5 = app.clone();
    let hb_name = id.name.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(HEARTBEAT_MS));
        let (targets, gone) = {
            let mut g = match STATE.lock() { Ok(g) => g, Err(_) => return };
            let Some(st) = g.as_mut() else { return };
            if !st.running || st.generation != generation { return; }
            let mut targets: Vec<Arc<Mutex<TcpStream>>> = Vec::new();
            let mut gone: Vec<String> = Vec::new();
            for (n, (s, last)) in st.peers.iter_mut() {
                if last.elapsed().as_secs() > PEER_TIMEOUT_SECS { gone.push(n.clone()); continue; }
                targets.push(s.clone());
            }
            for n in &gone { st.peers.remove(n); st.themes.remove(n); }   // 遍历结束后再删(不重蹈遍历中删改)
            (targets, gone)
        };
        let ping_id = match STATE.lock() { Ok(g) => match g.as_ref() { Some(st) => Ident { name: hb_name.clone(), mid: String::new(), theme: String::new(), token: st.my_token.clone() }, None => Ident { name: hb_name.clone(), mid: String::new(), theme: String::new(), token: String::new() } }, Err(_) => Ident { name: hb_name.clone(), mid: String::new(), theme: String::new(), token: String::new() } };
        for s in &targets { send_line(s, "PING", &ping_id); }
        for n in gone { to_shell(&app5, "peersChanged", &n, None); }
    });

    crate::kflog::kflog(&format!("lan: 服务启动 {}", name));
    Ok(())
}

pub fn lan_stop() -> Result<(), String> {
    // 先在锁内移走本代状态。发送 BYE 时可能已重新开启，不能再清空新一代。
    let previous = STATE.lock().map_err(|e| e.to_string())?.take();
    let Some(LanState { my_name, my_token, peers, daemon, listener, .. }) = previous else { return Ok(()) };
    // 先广播 BYE(对端立即感知下线,不再干等 10s 超时),再硬断
    let bye_id = Ident { name: my_name, mid: String::new(), theme: String::new(), token: my_token };
    for (_, (s, _)) in &peers { send_line(s, "BYE", &bye_id); }
    for (_, (s, _)) in peers {
        let _ = s.lock().map(|c| c.shutdown(Shutdown::Both));   // 读线程随即 EOF 退出
    }
    drop(listener);
    if let Some(d) = daemon { let _ = d.shutdown(); }
    crate::kflog::kflog("lan: 已关闭");
    Ok(())
}

/// 主动动作(托盘菜单 / 开发测试)。v1.7.21 点对点纪律(老板实锤"送一条鱼不能全体+亲密度"):
/// - PEEP 对唱与 macOS 一致，只向本机允许的邻居广播
/// - VISIT/FISH = 点对点:target 指定收件人;未指定则发给第一个【双向已配对】在线邻居
/// Some = 已写向对应连接，协议没有收件回执。None = 无合格收件人或写入失败。
pub fn lan_send(kind: String, target: Option<String>) -> Result<Option<String>, String> {
    let t = match kind.as_str() {
        "peep" => "PEEP", "visit" => "VISIT", "fish" => "FISH",
        _ => return Ok(None),
    };
    let cfg = crate::lan_cfg_load();
    if !cfg.on {return Ok(None);}
    let (targets, my_name) = {
        let g = STATE.lock().map_err(|e| e.to_string())?;
        let Some(st) = g.as_ref() else { return Ok(None) };
        let mut targets: Vec<(String, Arc<Mutex<TcpStream>>)> = Vec::new();
        if !st.running {return Ok(None);}
        for (name,(socket,last)) in &st.peers {
            if last.elapsed().as_secs() > PEER_TIMEOUT_SECS {continue;}
            if t=="PEEP" {
                if cfg.allowed.contains(name) {
                    targets.push((name.clone(),socket.clone()));
                }
            } else if eligible_target(name,target.as_deref(),&cfg.allowed,&cfg.inbound) {
                targets.push((name.clone(),socket.clone()));
                break;
            }
        }
        (targets, st.my_name.clone())
    };   // 锁外发送(评审 R5)
    let id = match crate::lan_cfg_load() { c => Ident { name: my_name, mid: String::new(), theme: String::new(), token: c.my_token } };
    let mut sent_to: Option<String> = None;
    for (n, s) in &targets { if send_line(s,t,&id) && sent_to.is_none() { sent_to = Some(n.clone()); } }
    Ok(sent_to)
}

/// 本端配对决定 → 通知对端(不在线则忽略:重连握手时 HELLO 后会自动补发 PAIR)
pub fn lan_notify_pair(name: &str, paired: bool, app: &AppHandle) {
    let (target, id) = {
        let g = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let Some(st) = g.as_ref() else { return };
        match st.peers.get(name) {
            Some((s, _)) => (s.clone(), Ident { name: st.my_name.clone(), mid: st.my_mid.clone(), theme: st.theme.clone(), token: st.my_token.clone() }),
            None => return,
        }
    };
    send_line(&target, if paired { "PAIR" } else { "UNPAIR" }, &id);
    let _ = app;
}

/// 双向已配对的在线邻居(托盘子菜单数据源:串门/送鱼选目标)
pub fn dual_online_names() -> Vec<String> {
    let c = crate::lan_cfg_load();
    let g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(st) = g.as_ref() else { return vec![] };
    let mut v: Vec<String> = st.peers.keys()
        .filter(|n| c.allowed.contains(n) && c.inbound.contains(n))
        .cloned().collect();
    v.sort();
    v
}

/// 在线邻居名单(托盘状态行用)
/// 在线邻居名单(按名字排序;托盘状态行与设置窗共用)
pub fn lan_peers() -> Vec<String> {
    let g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(st) = g.as_ref() else { return vec![] };
    let mut v: Vec<String> = st.peers.keys().cloned().collect();
    v.sort();
    v
}

/// mDNS 主机名(SRV 记录 target)。mdns-sd 的 register() 强制要求以 ".local." 结尾——
/// v1.7.0 起一直传裸 COMPUTERNAME 被拒,但旧代码 `let _ =` 吞错+在注册前就打
/// 「服务启动」日志,= Win 端 mDNS 服务从未注册成功过(v1.7.18 的错误留痕首次照出)。
/// 隐私红线(广播不含主机名):用机器指纹哈希派生,不泄漏 COMPUTERNAME。
fn lan_hostname() -> String {
    hostname_from_mid(&machine_id())
}

/// 虚拟网卡判据(纯函数,cfg 无关):IfType 环回/伪虚拟/隧道(RFC 2863:24/53/131),
/// 或友好名含已知虚拟标识(大小写不敏感)。WSL vSwitch 组播源选错(v1.7.18 真机实锤)靠它排除
#[cfg_attr(not(windows), allow(dead_code))]
fn adapter_is_virtual(if_type: u32, friendly_name: &str) -> bool {
    const BAD_TYPES: [u32; 3] = [24, 53, 131];
    const MARKERS: [&str; 13] = [
        "wsl", "default switch", "内部", "internal", "zerotier", "tailscale",
        "openvpn", "tap-", "tun ", "loopback", "vmware", "vbox", "bluestacks",
    ];
    let lf = friendly_name.to_lowercase();
    BAD_TYPES.contains(&if_type) || MARKERS.iter().any(|m| lf.contains(m))
}

/// 机器指纹:机器名哈希取 16 位十六进制(算法在 kf-core,与 Mac 侧的 IOPlatformUUID 哈希同款 FNV-1a)。
/// 同机多实例握手即断(老板红线:本机的鸟不跟本机的鸟通信)
fn machine_id() -> String {
    let src = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "kf-win".into());
    machine_hash(&src)
}

pub struct Lan;

impl Lan {
    /// 随机代号(与前端 shared.mjs lanCodename 同格式;Rust 侧兜底生成)
    pub fn lan_codename_stub() -> String {
        use std::time::{SystemTime, UNIX_EPOCH};
        let n = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.subsec_nanos() as u64).unwrap_or(0);
        kf_core::lan::codename((n % 0x10000) as u32)
    }
}

/// 枚举「不该跑 mDNS」的虚拟/隧道网卡的 IPv4 地址。
/// 判据:接口类型为环回/虚拟/隧道,或友好名带已知虚拟标识。枚举失败返回空
/// (=不过滤,退回全接口行为)。只影响 mDNS,不影响 TCP 连接地址选择。
#[cfg(windows)]
fn virtual_adapter_ipv4s() -> Vec<Ipv4Addr> {
    use windows::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, IP_ADAPTER_ADDRESSES_LH,
        GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST,
    };
    const AF_INET: u32 = 2;
    const IF_OPER_STATUS_UP: i32 = 1;
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut buf: Vec<u8> = vec![0; 16 * 1024];
    let mut size: u32 = buf.len() as u32;
    let mut rc = unsafe {
        GetAdaptersAddresses(AF_INET, flags, None, Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH), &mut size)
    };
    if rc == 111 && size as usize > buf.len() {
        // ERROR_BUFFER_OVERFLOW:按系统要求扩容重试一次
        buf = vec![0; size as usize];
        rc = unsafe {
            GetAdaptersAddresses(AF_INET, flags, None, Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH), &mut size)
        };
    }
    if rc != 0 { return vec![]; }

    let mut out = Vec::new();
    let mut cur = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
    while !cur.is_null() {
        unsafe {
            let a = &*cur;
            if a.OperStatus.0 == IF_OPER_STATUS_UP {
                let fname = if a.FriendlyName.is_null() {
                    String::new()
                } else {
                    String::from_utf16_lossy(a.FriendlyName.as_wide())
                };
                if adapter_is_virtual(a.IfType, &fname) {
                    let mut ua = a.FirstUnicastAddress;
                    while !ua.is_null() {
                        let u = &*ua;
                        let sa = u.Address.lpSockaddr;
                        if !sa.is_null() && *(sa as *const u16) == AF_INET as u16 {
                            // sockaddr_in 布局:family(2)+port(2)+addr(4);按字节取避开字节序坑
                            let b = std::slice::from_raw_parts(sa.cast::<u8>().add(4), 4);
                            out.push(Ipv4Addr::new(b[0], b[1], b[2], b[3]));
                        }
                        ua = u.Next;
                    }
                }
            }
            cur = a.Next;
        }
    }
    out
}

#[cfg(not(windows))]
fn virtual_adapter_ipv4s() -> Vec<Ipv4Addr> { vec![] }

#[cfg(test)]
mod tests {
    use super::*;

    // hostname 派生 / 令牌判定 / 主题消毒的用例已随实现迁入 kf-core(tests/win_parity.rs)

    // ── 虚拟网卡判据(v1.7.18 WSL 组播源真凶回归)──
    #[test]
    fn adapter_by_if_type() {
        assert!(adapter_is_virtual(24, "任意名"));   // softwareLoopback
        assert!(adapter_is_virtual(53, "任意名"));   // propVirtual
        assert!(adapter_is_virtual(131, "任意名"));  // tunnel
        assert!(!adapter_is_virtual(6, "以太网"));    // ethernetCsmacd=物理
    }
    #[test]
    fn adapter_by_markers() {
        for name in ["WSL", "Default Switch", "内部", "ZeroTier", "Tailscale",
                     "OpenVPN TAP", "TAP-Windows Adapter", "TUN Device", "Loopback",
                     "VMware Adapter", "VBox NIC", "BlueStacks"] {
            assert!(adapter_is_virtual(6, name), "应判虚拟: {name}");
        }
    }
    #[test]
    fn adapter_case_insensitive() {
        assert!(adapter_is_virtual(6, "vMwArE NeTwOrK"));
    }
    #[test]
    fn adapter_physical_names_pass() {
        assert!(!adapter_is_virtual(6, "Realtek PCIe GbE Family Controller"));
        assert!(!adapter_is_virtual(71, "Intel(R) Wi-Fi 6 AX201 160MHz"));   // 71=IEEE80211
    }
}

#[cfg(test)]
mod retry_tests {
    use super::*;

    fn peer(name: &str, port: u16) -> ServiceInfo {
        ServiceInfo::new(SERVICE_TYPE, name, "bird.local.", "192.0.2.1", port, None).unwrap()
    }

    #[test]
    fn transient_failure_retries_without_a_second_announcement_then_stops() {
        let mut retries = DialRetries::default();
        let mut now = RetryTime::now();
        let mut service = peer("test", 10000);
        for (round, seconds) in [3, 8, 20].into_iter().enumerate() {
            retries.schedule(service, round, now);
            now += Duration::from_secs(seconds);
            assert!(retries.due(now - Duration::from_millis(1)).is_none());
            let due = retries.due(now).unwrap();
            assert_eq!(due.attempt, round + 1);
            service = due.info;
            assert!(retries.next().is_none());
        }
        retries.schedule(service, 3, now);
        assert!(retries.next().is_none());
    }

    #[test]
    fn removal_replacement_and_sleep_invalidate_pending_dials() {
        let now = RetryTime::now();
        let mut retries = DialRetries::default();
        let info = peer("test", 1);
        retries.schedule(info.clone(), 0, now);
        assert!(!retries.accept(&info, now));
        assert_eq!(retries.next(), Some(now + Duration::from_secs(3)));
        assert!(retries.accept(&peer("test", 2), now));
        assert!(retries.next().is_none());
        retries.schedule(info.clone(), 0, now);
        retries.0.remove(info.get_fullname());
        assert!(retries.due(now + Duration::from_secs(3)).is_none());
        retries.schedule(info, 0, now);
        assert!(retries.due(now + Duration::from_secs(90)).is_none());
        assert!(retries.next().is_none());
    }

    #[test]
    fn new_announcement_after_sleep_wins_over_an_expired_retry() {
        let mut retries = DialRetries::default();
        let now = RetryTime::now();
        let same = peer("returning", 1);
        retries.schedule(same.clone(), 0, now);
        let wake = now + Duration::from_secs(90);
        assert!(retries.accept(&same, wake));
        assert!(retries.due(wake).is_none());
        assert!(retries.next().is_none());
    }

    #[test]
    fn retries_are_bounded_and_ordered() {
        let now = RetryTime::now();
        let mut retries = DialRetries::default();
        for n in 0..(RETRY_LIMIT + 10) {
            retries.schedule(peer(&format!("bird{n}"), 1), if n == 1 { 0 } else { 1 }, now);
        }
        assert_eq!(retries.0.len(), RETRY_LIMIT);
        let first = retries.due(now + Duration::from_secs(3)).unwrap();
        assert_eq!(first.info.get_fullname(), peer("bird1", 1).get_fullname());
        assert!(retries.due(now + Duration::from_secs(4)).is_none());
    }
}
