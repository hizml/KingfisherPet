//! `settings.json` 的落盘。读出来是什么、怎么校验、怎么从老版本迁移,都是纯逻辑,在 `shell::prefs`;
//! 这里只管文件与并发:全进程一把锁,读-改-写不走两次。
//!
//! 文件在 `%APPDATA%\KingfisherPet\settings.json`。老版本的扁平字符串键(`lang` / `lan_cfg` /
//! `autostart_init` / `tray_tip_done_any`)继续用老办法读写(`settings_snapshot` / `legacy_set`),回滚到老版本还认得。

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crate::shell::prefs::{self, State};

static LOCK: Mutex<()> = Mutex::new(());

// File reads and writes publish under LOCK, in disk order. The tray takes only
// a reference to the latest value, never the file lock on a warm open.
#[derive(Default)]
struct MenuCache(Mutex<Option<Arc<MenuSnapshot>>>);

struct MenuSnapshot {
    state: State,
    zh: Option<bool>,
}

impl MenuSnapshot {
    fn new(state: &State, root: &serde_json::Value) -> Self {
        let zh = match root.get("lang").and_then(|v| v.as_str()) {
            Some("zh") => Some(true),
            Some("en") => Some(false),
            _ => None,
        };
        Self { state: state.clone(), zh }
    }
}

impl MenuCache {
    fn latest(&self) -> Option<Arc<MenuSnapshot>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn publish(&self, value: MenuSnapshot) {
        let next = Arc::new(value);
        let previous = self.0.lock().unwrap_or_else(|e| e.into_inner()).replace(next);
        drop(previous);
    }

    fn get_or_read(&self, file_lock: &Mutex<()>, read: impl FnOnce() -> (State, serde_json::Value)) -> Arc<MenuSnapshot> {
        if let Some(value) = self.latest() { return value; }
        let _file = file_lock.lock().unwrap_or_else(|e| e.into_inner());
        // A writer may have completed between the first check and acquiring LOCK.
        if let Some(value) = self.latest() { return value; }
        let (state, root) = read();
        // read_locked publishes only valid data. A failed cold read gets a
        // one-use default, leaving the cache empty so the next open can retry.
        self.latest().unwrap_or_else(|| Arc::new(MenuSnapshot::new(&state, &root)))
    }
}

static MENU: MenuCache = MenuCache(Mutex::new(None));

fn path() -> PathBuf {
    let dir = std::env::var("APPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir())
        .join("KingfisherPet");
    let _ = std::fs::create_dir_all(&dir);
    dir.join("settings.json")
}

fn read() -> (State, serde_json::Value) {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    read_locked()
}

// A missing primary is a new install or an intentional reset. Never revive an
// old backup in that case. Transient read errors must not turn into default writes.
fn checked(text: &str) -> std::io::Result<(State, serde_json::Value)> {
    let text = text.trim_start_matches('\u{feff}');
    let root: serde_json::Value = serde_json::from_str(text)?;
    if !root.is_object() || root.get("state").is_some_and(|v| !v.is_object()) {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    Ok(prefs::load(text))
}

fn read_at(file: &std::path::Path) -> std::io::Result<(State,serde_json::Value)> {
    use std::io::ErrorKind;
    let text = match std::fs::read_to_string(file) {
        Ok(x) => x,
        Err(e) if e.kind()==ErrorKind::NotFound => return Ok(prefs::load("")),
        Err(e) if e.kind()==ErrorKind::InvalidData => String::new(),
        Err(e) => return Err(e),
    };
    checked(&text).or_else(|_| checked(&std::fs::read_to_string(file.with_extension("json.bak"))?))
}

fn read_locked() -> (State, serde_json::Value) {
    if let Ok((state,root))=read_at(&path()) {
        MENU.publish(MenuSnapshot::new(&state,&root));
        return (state,root);
    }
    prefs::load("")
}

fn replace_file(file: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::{fs,io::Write};
    let mut tmp=file.as_os_str().to_owned();
    tmp.push(format!(".{}-{}.tmp",std::process::id(), crate::now_ms()));
    let mut handle=fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    let result=(|| {
        handle.write_all(bytes)?;
        handle.sync_all()?;
        drop(handle);
        fs::rename(&tmp,file)
    })();
    if result.is_err() { let _=fs::remove_file(&tmp); }
    result
}

fn commit(file: &std::path::Path, text: &str) -> std::io::Result<()> {
    let bak=file.with_extension("json.bak");
    match std::fs::read(file) {
        Ok(old) => {
            if old==text.as_bytes() { return Ok(()); }
            if std::str::from_utf8(&old).ok().and_then(|s|checked(s).ok()).is_some() {
                replace_file(&bak,&old)?;
            }
        }
        Err(e) if e.kind()==std::io::ErrorKind::NotFound => replace_file(&bak,text.as_bytes())?,
        Err(e) => return Err(e),
    }
    replace_file(file,text.as_bytes())
}

fn write(root: &serde_json::Value, state: &State) -> std::io::Result<()> {
    commit(&path(),&prefs::save(root,state))?;
    MENU.publish(MenuSnapshot::new(state,root));
    Ok(())
}

pub fn try_update<F: FnOnce(&mut State, &mut serde_json::Value)>(f: F) -> std::io::Result<(State,serde_json::Value)> {
    let _g=LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut state,mut root)=read_at(&path())?;
    f(&mut state,&mut root);
    state.sanitize();
    write(&root,&state)?;
    Ok((state,root))
}

pub fn update<F: FnOnce(&mut State, &mut serde_json::Value)>(f: F) -> State {
    match try_update(f) {
        Ok((s,_)) => s,
        Err(e) => {
            crate::kflog::kflog(&format!("prefs: save failed {:?}",e.kind()));
            load()
        }
    }
}

/// 只读一份状态
pub fn load() -> State {
    read().0
}

/// Resolve system locale after both locks have been released.
pub fn menu_snapshot() -> (State, bool) {
    let snapshot = MENU.get_or_read(&LOCK, read_locked);
    (snapshot.state.clone(), snapshot.zh.unwrap_or_else(crate::is_zh))
}

/// One coherent settings read, including legacy values stored next to state.
pub fn settings_snapshot() -> std::io::Result<(State, serde_json::Value)> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (state, root) = read_at(&path())?;
    MENU.publish(MenuSnapshot::new(&state, &root));
    Ok((state, root))
}

/// Avoid cloning weather keys and every visit record on the emergency path.
pub fn menu_flags() -> (bool, bool) {
    let value = MENU.get_or_read(&LOCK, read_locked);
    (value.zh.unwrap_or_else(crate::is_zh), value.state.ui.sound)
}

/// 老格式的扁平字符串键
pub fn legacy_set(key: &str, val: &str) {
    update(|_, root| prefs::legacy_set(root, key, val));
}

/// 把主窗 localStorage 的全量内容(JSON 对象文本)搬进状态;只搬一次
#[tauri::command]
pub async fn migrate_local_storage(app: tauri::AppHandle, json: String) {
    // A committed migration never needs another backup or fsync on launch.
    if MENU.latest().is_some_and(|s| s.state.migrated_v2) { return; }
    let dump: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str::<serde_json::Value>(&json).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default();
    let mut changed = false;
    let Ok((state,_))=try_update(|s, _| changed = prefs::migrate_from_local_storage(s, &dump)) else {
        crate::kflog::kflog("prefs: migration postponed after I/O error");
        return;
    };
    if !changed {
        return;
    }
    crate::kflog::kflog("prefs: 老版本的 localStorage 已迁移进 settings.json");
    crate::on_state_reloaded(&app, &state, false);   // 旧主题只作备查，二代主题已在载入设置时确定
    // 成长状态不在这份"重载"里(它只送设置与主题):单独整份灌给运行中的脑。壳多半比这次迁移先起来,
    // 脑里那份还是迁移前的空值——不灌,首击之后老鸟的 80 分、孵化次数就被 1 分、0 次覆盖掉
    if let Some(h) = crate::shell() {
        h.send(crate::shell::Msg::GrowthRestore(state.growth.clone()));
        if let Some(pos) = state.pos.filter(|_| dump.contains_key("kf_x") && dump.contains_key("kf_y")) {
            h.send(crate::shell::Msg::PositionRestore(pos));
        }
    }
    // 迁来的天气配置(老版本开着天气的人)要马上生效:天气服务线程若在迁移前就看到"关",正睡着等 24 小时,
    // 这里叫醒它按新配置刷一次(开关没变的话它醒来读一遍、关着继续睡,不发请求)
    crate::shell::weathersvc::invalidate(&app);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warm_menu_reads_during_a_disk_write_and_sees_the_next_consistent_pair() {
        let cache = MenuCache::default();
        let file = Mutex::new(());
        let (mut state, mut root) = prefs::load(r#"{"lang":"zh"}"#);
        state.ui.sound = true;
        cache.publish(MenuSnapshot::new(&state, &root));
        let writing = file.lock().unwrap();
        let first = cache.get_or_read(&file, || panic!("a warm menu must not read disk"));
        state.ui.sound = false;
        prefs::legacy_set(&mut root, "lang", "en");
        cache.publish(MenuSnapshot::new(&state, &root));
        drop(writing);
        let next = cache.get_or_read(&file, || panic!("a completed write must publish"));
        assert!(first.state.ui.sound && first.zh == Some(true));
        assert!(!next.state.ui.sound && next.zh == Some(false));
    }

    #[test]
    fn missing_settings_are_retried_and_system_language_is_not_resolved_under_lock() {
        let cache = MenuCache::default();
        let file = Mutex::new(());
        let first = cache.get_or_read(&file, || prefs::load(""));
        assert!(first.zh.is_none() && cache.latest().is_none());
        let next = cache.get_or_read(&file, || {
            let (s, root) = prefs::load(r#"{"lang":"system","state":{"growth":{"intimacy":70}}}"#);
            cache.publish(MenuSnapshot::new(&s, &root));
            (s, root)
        });
        assert!(file.try_lock().is_ok() && cache.0.try_lock().is_ok());
        assert!(next.zh.is_none());
        assert_eq!(next.state.growth.intimacy, 70);
    }

    #[test]
    fn legacy_and_state_live_in_one_file_without_clobbering_each_other() {
        // 纯逻辑那一层已经测过往返;这里只确认对外的两把钥匙指向同一个 JSON 根
        let (state, mut root) = prefs::load(r#"{"lang":"en"}"#);
        assert_eq!(prefs::legacy_str(&root, "lang").as_deref(), Some("en"));
        prefs::legacy_set(&mut root, "autostart_init", "1");
        let text = prefs::save(&root, &state);
        let (back, root2) = prefs::load(&text);
        assert_eq!(back, state);
        assert_eq!(prefs::legacy_str(&root2, "lang").as_deref(), Some("en"));
        assert_eq!(prefs::legacy_str(&root2, "autostart_init").as_deref(), Some("1"));
    }
}

#[test]
fn truncated_primary_recovers_without_overwriting_a_good_backup() {
    let dir=std::env::temp_dir().join(format!("fei-prefs-{}-{}",std::process::id(),crate::now_ms()));
    std::fs::create_dir(&dir).unwrap();
    let f=dir.join("settings.json");
    let first=r#"{"lang":"en","state":{"growth":{"intimacy":81}}}"#;
    commit(&f,first).unwrap();
    commit(&f,r#"{"lang":"zh"}"#).unwrap();
    std::fs::write(&f,b"{").unwrap();
    assert_eq!(read_at(&f).unwrap().0.growth.intimacy,81);
    commit(&f,first).unwrap();
    assert_eq!(std::fs::read_to_string(f.with_extension("json.bak")).unwrap(),first);
    std::fs::remove_file(&f).unwrap();
    assert_eq!(read_at(&f).unwrap().0.growth.intimacy,0);
    std::fs::remove_file(f.with_extension("json.bak")).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

// One ordered writer for animation-side changes. Saving a position may otherwise
// block a frame twice (backup and primary). Read/merge under LOCK on the worker,
// so a settings form saving concurrently never loses its unrelated keys.
#[derive(Default)]
struct Pending {
    growth: Option<prefs::Growth>,
    pos: Option<(i64,i64)>,
    days: std::collections::HashMap<&'static str,i64>,
}
impl Pending {
    fn empty(&self)->bool { self.growth.is_none() && self.pos.is_none() && self.days.is_empty() }
    fn apply(&self, s:&mut State) {
        if let Some(ref g)=self.growth { s.growth=g.clone(); }
        if let Some(p)=self.pos { s.pos=Some(p); }
        for (&key,&day) in &self.days { s.remember(key,day); }
    }
}
#[derive(Default)]
struct SaveQueue {
    pending: Pending,
    active: bool,
}
static SAVES: std::sync::OnceLock<(Mutex<SaveQueue>,std::sync::Condvar)> = std::sync::OnceLock::new();
fn saves()->&'static (Mutex<SaveQueue>,std::sync::Condvar) {
    SAVES.get_or_init(Default::default)
}
fn drain_saves() {
    let (lock,flushed)=saves();
    loop {
        let next={
            let mut q=lock.lock().unwrap_or_else(|e|e.into_inner());
            if q.pending.empty() {
                q.active=false;
                flushed.notify_all();
                return;
            }
            std::mem::take(&mut q.pending)
        };
        for wait in [0,80,250] {
            if wait>0 {std::thread::sleep(std::time::Duration::from_millis(wait));}
            match try_update(|s,_|next.apply(s)) {
                Ok(_) => break,
                Err(e) if wait==250 => crate::kflog::kflog(&format!("prefs: background save failed {:?}",e.kind())),
                _=>{}
            }
        }
    }
}
#[cfg_attr(not(windows),allow(dead_code))]
fn schedule(edit:impl FnOnce(&mut Pending)) {
    let mut q=saves().0.lock().unwrap_or_else(|e|e.into_inner());
    edit(&mut q.pending);
    if q.active { return; }
    q.active=true;
    drop(q);
    if std::thread::Builder::new().name("fei-save".into()).spawn(drain_saves).is_err() {
        drain_saves();
    }
}
pub fn flush() {
    let (lock,flushed)=saves();
    let q=lock.lock().unwrap_or_else(|e|e.into_inner());
    let _ = flushed.wait_timeout_while(q,std::time::Duration::from_secs(3),|q|q.active);
}
#[cfg(windows)]
pub fn save_growth(g:&prefs::Growth) {schedule(|p|p.growth=Some(g.clone()));}
#[cfg(windows)]
pub fn save_pos(x:i64,y:i64) {schedule(|p|p.pos=Some((x,y)));}
#[cfg(windows)]
pub fn mark(key:&'static str,day:i64) {
    if MENU.latest().is_some_and(|m|m.state.album.contains_key(key)){return;}
    schedule(|p|{p.days.entry(key).or_insert(day);});
}

#[test]
fn pending_writes_merge_only_their_fields() {
    let mut p=Pending::default();
    let mut s=State::default();
    s.ui.sound=false;
    s.remember("visit",20430);
    p.days.insert("visit",20432);
    p.days.insert("fish",20433);
    p.growth=Some(prefs::Growth{intimacy:78,..Default::default()});
    p.pos=Some((-240,100));
    p.apply(&mut s);
    assert!(!s.ui.sound);
    assert_eq!(s.album["visit"],20430);
    assert_eq!(s.album["fish"],20433);
    assert_eq!(s.growth.intimacy,78);
    assert_eq!(s.pos,Some((-240,100)));
}
