//! kf-core:翡(KingfisherPet)两端共用的核心逻辑。
//!
//! 纪律:
//! - 纯逻辑:不依赖任何平台 API、不持有定时器、不发网络请求;输入输出全是普通数据。
//! - 不写会 panic 的路径:不用 `unwrap` / `expect`,索引先判界,除法先判零,字符串切片用 `chars()`。
//!   release 下 panic 一旦越过 C ABI 就是杀进程(`src/ffi.rs` 的每个入口都 `catch_unwind`,但那是兜底不是许可)。
//! - 依赖方向只有一个:平台壳(AppKit / Tauri)依赖本 crate,本 crate 不知道壳的存在。
//! - 行为参数(时长 / 权重 / 冷却)保持原值;要改先改这里,两端自然一致。
//! - 坐标系:y 向下、原点在鸟所在屏的左上角、单位是逻辑点(与贴图、Windows 一致);Mac 壳负责与 NS 坐标互转。

pub mod brain;
pub mod ffi;
pub mod growth;
pub mod lan;
pub mod rhythm;
pub mod version;
pub mod weather;

/// 核心版本号。诊断信息里打印,远程排障时先对账"装的包里是哪一版核心"。
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
