//! `settings.json` 的落盘。读出来是什么、怎么校验、怎么从老版本迁移,都是纯逻辑,在 `shell::prefs`;
//! 这里只管文件与并发:全进程一把锁,读-改-写不走两次。
//!
//! 文件在 `%APPDATA%\KingfisherPet\settings.json`。老版本的扁平字符串键(`lang` / `lan_cfg` /
//! `autostart_init` / `tray_tip_done_any`)继续用老办法读写(`legacy_get` / `legacy_set`),回滚到老版本还认得。

use std::path::PathBuf;
use std::sync::Mutex;

use crate::shell::prefs::{self, State};

static LOCK: Mutex<()> = Mutex::new(());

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
    let text = std::fs::read_to_string(path()).unwrap_or_default();
    prefs::load(&text)
}

fn write(root: &serde_json::Value, state: &State) {
    let text = prefs::save(root, state);
    let _ = std::fs::write(path(), text);
}

/// 读-改-写:在锁里改状态与整份 JSON,落盘,返回改完的状态。改不了就保持原样(不 panic)。
pub fn update<F: FnOnce(&mut State, &mut serde_json::Value)>(f: F) -> State {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut state, mut root) = {
        let text = std::fs::read_to_string(path()).unwrap_or_default();
        prefs::load(&text)
    };
    f(&mut state, &mut root);
    state.sanitize();
    write(&root, &state);
    state
}

/// 只读一份状态
pub fn load() -> State {
    read().0
}

/// 老格式的扁平字符串键
pub fn legacy_get(key: &str) -> Option<String> {
    let (_, root) = read();
    prefs::legacy_str(&root, key)
}

pub fn legacy_set(key: &str, val: &str) {
    update(|_, root| prefs::legacy_set(root, key, val));
}

/// 把主窗 localStorage 的全量内容(JSON 对象文本)搬进状态;只搬一次
#[tauri::command]
pub fn migrate_local_storage(app: tauri::AppHandle, json: String) {
    let dump: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str::<serde_json::Value>(&json).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default();
    let mut changed = false;
    let state = update(|s, _| changed = prefs::migrate_from_local_storage(s, &dump));
    if !changed {
        return;
    }
    crate::kflog::kflog("prefs: 老版本的 localStorage 已迁移进 settings.json");
    crate::on_state_reloaded(&app, &state, true);   // 迁来的主题要让渲染器换装
}

#[cfg(test)]
mod tests {
    use super::*;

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
