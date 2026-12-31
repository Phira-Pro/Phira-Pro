//! 联机对战的线协议。
//!
//! 传输层见 `transport`（内置 iroh：点对点打洞，打不通自动退回中继）。
//! 一条双向流上一来一回的帧格式：4 字节大端长度 + JSON 体。房间状态也就几 KB，
//! 32 人广播一次不超过几十 KB，不做压缩。

use serde::{Deserialize, Serialize};

/// 单帧上限，防止对端发畸形长度把内存吃光。
pub const MAX_FRAME: usize = 4 * 1024 * 1024;

/// Phira 单曲满分（AP 就是 1000000）。
pub const MAX_SCORE: u32 = 1_000_000;

/// 一个房间的座位数。
pub const MAX_PLAYERS: usize = 32;

/// 一局最多打几首。
pub const MAX_SONGS: usize = 9;

/// 客机拨号后第一句：报名字。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Hello {
    pub name: String,
}

/// 玩家能发出的动作。多人计分赛只有「交分」这一件事需要上传。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Act {
    /// 提交本曲结算分（0 ~ `MAX_SCORE`）。同一曲只能交一次。
    Submit { score: u32 },
}

/// 帧内容。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Msg {
    /// 客机 → 房主。
    Hello(Hello),
    /// 客机 → 房主。
    Act(Act),
    /// 房主 → 全部客机。
    State(Box<RoomState>),
    /// 房主 → 单个客机（人满了、名字重复等）。
    Rejected { why: String },
}

/// 曲池里的一首（就是「曲名 + 难度」）。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Song {
    /// 曲名，和 Phira 曲库里的名字对齐，大家靠它认同一张谱。
    pub title: String,
    /// 难度（EZ / HD / IN / AT …）。
    pub diff: String,
    /// 定数，纯展示。
    pub level: String,
}

impl Song {
    /// 「曲名 IN 15.6」这样的单行标签。
    pub fn label(&self) -> String {
        let mut s = self.title.clone();
        if !self.diff.is_empty() {
            s.push(' ');
            s.push_str(&self.diff);
        }
        if !self.level.is_empty() {
            s.push(' ');
            s.push_str(&self.level);
        }
        s
    }
}

/// 房间阶段。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    /// 凑人，房主随时可以开赛。
    Lobby,
    /// 逐曲开打：一首打完所有人交分，揭晓本曲榜，再下一首。
    Songs,
    /// 全部打完，总分排名定了。
    Final,
}

impl Phase {
    pub fn text(self) -> &'static str {
        match self {
            Self::Lobby => "等人进房",
            Self::Songs => "比赛中",
            Self::Final => "已结束",
        }
    }
}

/// 排行榜上的一行。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RankRow {
    pub name: String,
    /// 还在线（断线的人分数保留，但不再挡着揭晓）。
    pub online: bool,
    /// 本曲是否已交分。
    pub submitted: bool,
    /// 本曲分数；只有揭晓后才有值。
    pub score: Option<u32>,
    /// 已计入的总分（只算揭晓过的曲目）。
    pub total: u32,
    /// 单曲最高分，用来破同分。
    pub best: u32,
    /// 名次，从 1 起；同分同名次。
    pub rank: usize,
    /// 是不是「我」。
    pub me: bool,
}

/// 房主打包给界面（和所有客机）的快照。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RoomState {
    pub phase: Phase,
    /// 房间短号，方便口头报。
    pub room: String,
    /// 房主的连接码（转发给新人用）。
    pub code: String,
    /// 座位数。
    pub capacity: usize,
    /// 一局打几首。
    pub song_count: usize,
    /// 曲池里有几首可选。
    pub pool_size: usize,
    /// 已经抽定的赛曲（Lobby 阶段为空）。
    pub songs: Vec<Song>,
    /// 当前第几首（0 起）。
    pub cursor: usize,
    /// 本曲分数是否已揭晓。
    pub revealed: bool,
    /// 在线人数。
    pub online: usize,
    /// 本曲已交人数。
    pub submitted: usize,
    /// 排行榜（按名次排好）。
    pub rows: Vec<RankRow>,
    pub host_name: String,
    pub message: String,
}

impl RoomState {
    /// 当前这曲（不在比赛中时给 None）。
    pub fn current(&self) -> Option<&Song> {
        if self.phase == Phase::Songs {
            self.songs.get(self.cursor)
        } else {
            None
        }
    }

    /// 我自己的那行。
    pub fn mine(&self) -> Option<&RankRow> {
        self.rows.iter().find(|row| row.me)
    }
}

/// 打包一帧。
pub fn encode(msg: &Msg) -> Vec<u8> {
    let body = match serde_json::to_vec(msg) {
        Ok(body) => body,
        Err(err) => {
            tracing::error!("联机消息序列化失败：{err}");
            return Vec::new();
        }
    };
    let mut frame = Vec::with_capacity(4 + body.len());
    frame.extend_from_slice(&(body.len() as u32).to_be_bytes());
    frame.extend_from_slice(&body);
    frame
}

/// 从缓冲区里取一帧；不够一帧就返回 None（调用方继续读）。
///
/// 粘包、半帧都靠这层处理：`buf` 是累积缓冲，取走的字节会被移掉。
pub fn decode(buf: &mut Vec<u8>) -> Option<Msg> {
    if buf.len() < 4 {
        return None;
    }
    let len = u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
    if len == 0 || len > MAX_FRAME {
        tracing::error!("联机帧长度异常：{len}");
        buf.clear();
        return None;
    }
    if buf.len() < 4 + len {
        return None;
    }
    let msg = serde_json::from_slice::<Msg>(&buf[4..4 + len]).ok();
    if msg.is_none() {
        tracing::error!("联机帧解析失败，跳过 {} 字节", len);
    }
    buf.drain(..4 + len);
    msg
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(score: u32) -> Msg {
        Msg::Act(Act::Submit { score })
    }

    #[test]
    fn roundtrip() {
        let frame = encode(&msg(900_000));
        let mut buf = frame.clone();
        match decode(&mut buf) {
            Some(Msg::Act(Act::Submit { score })) => assert_eq!(score, 900_000),
            other => panic!("解出来不对：{other:?}"),
        }
        assert!(buf.is_empty(), "取完帧要清干净");
    }

    #[test]
    fn sticky_and_half_frames() {
        // 两条消息粘在一个缓冲里
        let mut buf = encode(&msg(1));
        buf.extend_from_slice(&encode(&msg(2)));
        // 再切开半帧：先只给前 3 字节
        let half = buf.len() / 2;
        let mut partial = buf[..3].to_vec();
        assert!(decode(&mut partial).is_none(), "不够 4 字节不能出帧");
        partial.extend_from_slice(&buf[3..half]);
        // 到这里第一帧可能完整也可能不完整，取到多少算多少
        let mut got = Vec::new();
        while let Some(m) = decode(&mut partial) {
            if let Msg::Act(Act::Submit { score }) = m {
                got.push(score);
            }
        }
        partial.extend_from_slice(&buf[half..]);
        while let Some(m) = decode(&mut partial) {
            if let Msg::Act(Act::Submit { score }) = m {
                got.push(score);
            }
        }
        assert_eq!(got, vec![1, 2]);
        assert!(partial.is_empty());
    }

    #[test]
    fn weird_length_is_dropped() {
        let mut buf = vec![0u8, 0, 0, 0];
        assert!(decode(&mut buf).is_none());
        assert!(buf.is_empty(), "长度 0 的帧要丢掉");
    }
}
