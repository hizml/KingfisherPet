//! 壳线程的运行时:消息队列、给别的线程读的状态快照、主循环。
//!
//! 别的线程只拿到 [`ShellHandle`]:往队列里塞 [`Msg`]、读一份快照、让它停。壳的状态本身只属于壳线程。
//!
//! 主循环的节拍完全听脑的:`next_tick()` 说停就无限期等消息,说 33 / 16 毫秒就等到点。
//! "等待"这件事抽成 [`Waiter`]:真机用条件变量,测试用脚本——所以主循环的逻辑能在没有线程、没有时钟的地方验。

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use super::{Msg, Shell, Tick};

/// 给别的线程看的壳状态(诊断、托盘菜单、看门狗用)。每次壳处理完一条消息或跑完一拍刷新。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    /// 用户意图上鸟显示着(勿扰时窗口被撤走,这个仍是 true)
    pub visible: bool,
    pub sleeping: bool,
    pub waking: bool,
    pub dnd: bool,
    pub dragging: bool,
    /// 当前贴图序列名
    pub anim: String,
    pub miss_elapsed_ms: i64,
    pub anim_elapsed_ms: i64,
    /// 朝向(渲染器重载后要对上)
    pub facing_right: bool,
    /// 正在移动(含掉出屏幕、飞出屏幕这些故意出屏的演出):看门狗别把它拽回来
    pub moving: bool,
    /// 正在掉出屏幕(隐藏途中)
    pub falling: bool,
    /// 鸟显示着、醒着、不在勿扰里,脑却没有任何待办——卡住了,看门狗要熔断
    pub stalled: bool,
    pub growth: super::prefs::Growth,
    /// 最近一拍的墙钟(Unix 毫秒):壳线程还活着吗
    pub ticked_at_ms: i64,
    /// 一共跑过多少拍
    pub steps: u64,
}

#[derive(Default)]
struct Inner {
    queue: Mutex<VecDeque<Msg>>,
    wake: Condvar,
    snapshot: Mutex<Snapshot>,
    stop: AtomicBool,
}

/// 壳的对外句柄(可克隆;克隆的是同一个队列)
#[derive(Clone)]
pub struct ShellHandle {
    inner: Arc<Inner>,
}

impl Default for ShellHandle {
    fn default() -> Self {
        ShellHandle::new()
    }
}

impl ShellHandle {
    pub fn new() -> ShellHandle {
        ShellHandle { inner: Arc::new(Inner::default()) }
    }

    /// 塞一条消息并叫醒壳线程。任何线程都可以调;永不阻塞在壳上。
    pub fn send(&self, msg: Msg) {
        if let Ok(mut q) = self.inner.queue.lock() {
            q.push_back(msg);
        }
        self.inner.wake.notify_one();
    }

    fn pop(&self) -> Option<Msg> {
        self.inner.queue.lock().unwrap_or_else(|e| e.into_inner()).pop_front()
    }

    fn publish(&self, s: Snapshot) {
        *self.inner.snapshot.lock().unwrap_or_else(|e| e.into_inner()) = s;
    }

    /// 最近一份状态快照(壳还没跑起来时字段全为零值)
    pub fn snapshot(&self) -> Snapshot {
        self.inner.snapshot.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// 让壳线程退出(关进程前调)
    pub fn stop(&self) {
        self.inner.stop.store(true, Ordering::Relaxed);
        self.inner.wake.notify_all();
    }

    fn stopped(&self) -> bool {
        self.inner.stop.load(Ordering::Relaxed)
    }
}

/// 等待"有消息来"或"到点"。返回 true = 现在有消息待处理。
pub trait Waiter {
    fn wait(&mut self, timeout_ms: Option<u64>) -> bool;
}

/// 真机:条件变量。`None` = 无限期等到消息;`Some(ms)` = 到点或等到消息,先到先算。
#[cfg_attr(not(windows), allow(dead_code))]
pub struct CondvarWaiter {
    inner: Arc<Inner>,
}

impl CondvarWaiter {
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn new(handle: &ShellHandle) -> CondvarWaiter {
        CondvarWaiter { inner: Arc::clone(&handle.inner) }
    }
}

impl Waiter for CondvarWaiter {
    fn wait(&mut self, timeout_ms: Option<u64>) -> bool {
        let mut q = self.inner.queue.lock().unwrap_or_else(|e| e.into_inner());
        if q.is_empty() {
            match timeout_ms {
                None => {
                    while q.is_empty() && !self.inner.stop.load(Ordering::Relaxed) {
                        q = self.inner.wake.wait(q).unwrap_or_else(|e| e.into_inner());
                    }
                }
                Some(ms) => {
                    let (q2, _) = self
                        .inner
                        .wake
                        .wait_timeout(q, std::time::Duration::from_millis(ms))
                        .unwrap_or_else(|e| e.into_inner());
                    q = q2;
                }
            }
        }
        !q.is_empty()
    }
}

fn snapshot_of<P: super::Platform>(shell: &Shell<P>, ticked_at_ms: i64, steps: u64) -> Snapshot {
    let b = shell.brain();
    Snapshot {
        visible: b.is_on_screen(),
        sleeping: b.is_user_sleeping(),
        waking: b.is_waking(),
        dnd: b.is_dnd(),
        dragging: b.is_dragging(),
        anim: b.anim().name().to_string(),
        miss_elapsed_ms: b.miss_elapsed_ms(),
        anim_elapsed_ms: shell.anim_elapsed_ms(shell.last_now) as i64,
        facing_right: b.facing_right(),
        moving: b.is_moving(),
        falling: b.anim() == super::Anim::Dead,
        stalled: b.is_stalled(),
        growth: shell.growth().clone(),
        ticked_at_ms,
        steps,
    }
}

/// 壳线程的主循环。`real_now` 给墙钟(Unix 毫秒,只用来写快照);`before_step` 在每一拍之前调
/// (真机上是空的;测试借它拨假时钟)。
pub fn run_loop<P: super::Platform>(
    shell: &mut Shell<P>,
    handle: &ShellHandle,
    waiter: &mut impl Waiter,
    real_now: impl Fn() -> i64,
    before_step: &mut dyn FnMut(&mut Shell<P>),
) {
    let mut steps = 0u64;
    handle.publish(snapshot_of(&shell, real_now(), steps));
    loop {
        // 先把积压的消息处理完
        while let Some(msg) = handle.pop() {
            shell.handle(msg);
            handle.publish(snapshot_of(&shell, real_now(), steps));
            if handle.stopped() {
                return;
            }
        }
        let has_msg = waiter.wait(shell.next_tick().interval_ms());
        if handle.stopped() {
            return;
        }
        if has_msg {
            continue;
        }
        // 到点醒的。等着等着状态可能变了(比如最后一张计时器在上一拍走完):不用跑就回去接着等
        if shell.next_tick() == Tick::Stop {
            continue;
        }
        before_step(shell);
        shell.step();
        steps += 1;
        handle.publish(snapshot_of(&shell, real_now(), steps));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::test_support::*;
    use kf_core::brain::{Anim, Event, MenuAction};

    /// 按脚本回应的等待器:记下每次被要求的超时;脚本给 `Msg` 就真的塞一条消息并报告"有消息",
    /// 给 `Timeout` 就报告"到点"。脚本用完 = 测试结束,让壳停。
    struct Scripted {
        handle: ShellHandle,
        timeouts: Vec<Option<u64>>,
        script: VecDeque<Step>,
    }
    enum Step {
        Timeout,
        Msg(Msg),
    }
    impl Waiter for Scripted {
        fn wait(&mut self, timeout_ms: Option<u64>) -> bool {
            self.timeouts.push(timeout_ms);
            match self.script.pop_front() {
                Some(Step::Msg(m)) => {
                    self.handle.send(m);
                    true
                }
                Some(Step::Timeout) => false,
                None => {
                    self.handle.stop();
                    false
                }
            }
        }
    }

    /// 跑一段:每拍拨 33 毫秒;最多跑 `max_steps` 拍(防死循环)
    fn drive(s: Shell<Fake>, script: Vec<Step>, max_steps: u64) -> (Shell<Fake>, ShellHandle, Vec<Option<u64>>, u64) {
        let handle = ShellHandle::new();
        let mut w = Scripted { handle: handle.clone(), timeouts: Vec::new(), script: script.into() };
        let mut steps = 0u64;
        let h2 = handle.clone();
        let mut s = s;
        run_loop(&mut s, &handle, &mut w, || 0, &mut |sh: &mut Shell<Fake>| {
            if steps >= max_steps {
                h2.stop();
                return;
            }
            steps += 1;
            sh.platform().now += 33;
        });
        (s, handle, w.timeouts, steps)
    }

    #[test]
    fn an_idle_bird_ticks_at_30hz() {
        let s = hatched();
        let (s, _, timeouts, steps) = drive(s, vec![Step::Timeout, Step::Timeout, Step::Timeout], 10);
        assert_eq!(steps, 3);
        assert_eq!(&timeouts[..3], &[Some(33), Some(33), Some(33)]);
        assert_eq!(s.brain().anim(), Anim::Idle);
    }

    #[test]
    fn a_moving_bird_ticks_at_60hz() {
        let mut s = hatched();
        s.platform().facts.cursor = (500.0, 600.0);
        s.handle(Msg::Event(Event::Menu(MenuAction::CallOver)));
        let (s, _, timeouts, _) = drive(s, vec![Step::Timeout, Step::Timeout, Step::Timeout], 10);
        assert_eq!(&timeouts[..3], &[Some(16), Some(16), Some(16)]);
        assert!(s.brain().is_moving());
    }

    #[test]
    fn a_hidden_bird_sleeps_until_a_message_wakes_it() {
        let mut s = hatched();
        s.handle(Msg::Event(Event::Menu(MenuAction::ToggleVisibility)));
        run(&mut s, 1500);
        assert_eq!(s.next_tick(), Tick::Stop);
        let (s, handle, timeouts, steps) = drive(s, vec![Step::Msg(Msg::Event(Event::Menu(MenuAction::ToggleVisibility))), Step::Timeout, Step::Timeout], 10);
        assert_eq!(timeouts[0], None, "隐藏着:无限期等,不空转");
        assert_eq!(&timeouts[1..3], &[Some(33), Some(33)], "显示之后恢复 30Hz");
        assert_eq!(steps, 2);
        assert!(handle.snapshot().visible);
        assert_ne!(s.next_tick(), Tick::Stop, "重新显示之后脑又要节拍了");
    }

    #[test]
    fn snapshot_reflects_the_brain_for_other_threads() {
        let s = hatched();
        let (s, handle, _, _) = drive(s, vec![Step::Timeout], 10);
        let snap = handle.snapshot();
        assert!(snap.visible && !snap.sleeping && !snap.dnd && !snap.stalled);
        assert_eq!(snap.anim, "idle");
        assert_eq!(snap.steps, 1);
        assert_eq!(snap.growth, s.growth().clone());
        let mut s = hatched();
        s.handle(Msg::Event(Event::UserAway { system_sleep: false }));
        let (_, handle, _, _) = drive(s, vec![], 10);
        let snap = handle.snapshot();
        assert!(snap.sleeping && snap.visible && snap.anim == "sleep", "{snap:?}");
    }

    #[test]
    fn reloaded_renderer_can_rejoin_the_mishap_at_the_current_frame() {
        let mut s = hatched();
        assert_eq!(snapshot_of(&s, 0, 0).miss_elapsed_ms, 0);
        s.handle(Msg::Event(Event::Menu(MenuAction::Miss)));
        s.platform().now += 2500;
        s.step();
        let snap = snapshot_of(&s, 0, 1);
        assert_eq!(snap.anim, "miss");
        assert_eq!(snap.miss_elapsed_ms, 2500);
        s.handle(Msg::Event(Event::Menu(MenuAction::Sing)));
        assert_eq!(snapshot_of(&s, 0, 2).miss_elapsed_ms, 0);
    }

    #[test]
    fn a_message_arriving_mid_flight_is_handled_before_the_next_step() {
        let s = hatched();
        let script = vec![Step::Msg(Msg::Event(Event::Click)), Step::Timeout, Step::Timeout];
        let (s, _, timeouts, steps) = drive(s, script, 10);
        assert_eq!(steps, 2, "先处理消息,之后才跑拍");
        assert_eq!(&timeouts[..3], &[Some(33), Some(33), Some(33)]);
        assert_eq!(s.brain().anim(), Anim::Happy);
        assert_eq!(s.growth().intimacy, 1);
    }
}
