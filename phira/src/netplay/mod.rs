//! 联机对战：协议、房间状态机、内置穿透传输。
//!
//! 三层分工：
//! - [`protocol`]：跑在一条双向流上的消息格式（4 字节长度前缀 + JSON）
//! - [`room`]：多人计分赛状态机（最多 32 人，逐曲交分、全员揭晓、按总分排名），
//!   房主那台机器裁决
//! - [`transport`]：内置 iroh 穿透（打洞直连 + 中继兜底），玩家只交换连接码
pub mod protocol;
pub mod room;
pub mod transport;
