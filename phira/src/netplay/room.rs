//! 房间状态机：多人计分赛，一房最多 32 人，跟 Phira 本家的联机规模对齐。
//!
//! 一局流程：凑人 → 房主「开始比赛」（从曲池里随机抽 N 首）→ 逐曲开打
//! → 每人填结算分 → 全员交齐自动揭晓本曲 → 房主「下一首」
//! → 全部打完按总分排名（同分比单曲最高分，再同就并列）。
//!
//! 房主那台机器持有本结构，客机只发 `Act::Submit`、收 `RoomState`。
//! 分数在揭晓前对别人不可见，避免照着别人的分打。

use super::protocol::{Act, Phase, RankRow, RoomState, Song, MAX_PLAYERS, MAX_SCORE, MAX_SONGS};

/// 房主的 peer id 固定为 0，客机从 1 起由房主分配。
pub const HOST_PEER: u64 = 0;

struct Player {
    peer: u64,
    name: String,
    online: bool,
    /// 每曲的分数，长度 = `song_count`，None 表示还没交。
    scores: Vec<Option<u32>>,
}

/// 房间机。
pub struct Room {
    /// 房间短号（口头报给朋友用的那种）。
    pub room: String,
    /// 房主连接码。
    pub code: String,
    /// 座位数。
    pub capacity: usize,
    /// 曲池：房主挑好的本地曲库子集。
    pub pool: Vec<Song>,
    /// 一局打几首。
    pub song_count: usize,
    /// 抽定的赛曲。
    pub songs: Vec<Song>,
    /// 打到第几首。
    pub cursor: usize,
    pub phase: Phase,
    /// 本曲是否已揭晓。
    pub revealed: bool,
    /// 给界面看的一句话。
    pub message: String,
    players: Vec<Player>,
    rng: u64,
}

impl Room {
    /// 房主建房。`song_count` 会被夹到 1 ~ `MAX_SONGS`。
    pub fn new(
        room: impl Into<String>,
        code: impl Into<String>,
        pool: Vec<Song>,
        song_count: usize,
        host_name: impl Into<String>,
    ) -> Self {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        let song_count = song_count.clamp(1, MAX_SONGS);
        let host = Player {
            peer: HOST_PEER,
            name: host_name.into(),
            online: true,
            scores: vec![None; song_count],
        };
        Self {
            room: room.into(),
            code: code.into(),
            capacity: MAX_PLAYERS,
            pool,
            song_count,
            songs: Vec::new(),
            cursor: 0,
            phase: Phase::Lobby,
            revealed: false,
            message: "把连接码发给朋友，等人齐了房主点「开始比赛」".into(),
            players: vec![host],
            rng: seed | 1,
        }
    }

    pub fn host_name(&self) -> String {
        self.players.first().map(|p| p.name.clone()).unwrap_or_default()
    }

    pub fn online_count(&self) -> usize {
        self.players.iter().filter(|p| p.online).count()
    }

    /// 有人进房。名字重了自动加序号，避免排行榜上看不出谁是谁。
    pub fn join(&mut self, peer: u64, name: &str) -> Result<usize, String> {
        if self.phase != Phase::Lobby {
            return Err("比赛已经开始了，等这局结束再加吧".into());
        }
        if self.players.len() >= self.capacity {
            return Err(format!("房间满了（{} 人）", self.capacity));
        }
        let mut name = name.trim().chars().take(16).collect::<String>();
        if name.is_empty() {
            name = "玩家".into();
        }
        let base = name.clone();
        let mut n = 2;
        while self.players.iter().any(|p| p.name == name) {
            name = format!("{base} {n}");
            n += 1;
        }
        self.players.push(Player {
            peer,
            name: name.clone(),
            online: true,
            scores: vec![None; self.song_count],
        });
        self.message = format!("{name} 进来了（{} 人）", self.players.len());
        Ok(self.players.len() - 1)
    }

    /// 有人断线：分数保留，但不参与者挡着「全员交齐」。
    pub fn leave(&mut self, peer: u64) {
        if let Some(p) = self.players.iter_mut().find(|p| p.peer == peer) {
            p.online = false;
            if p.peer != HOST_PEER {
                self.message = format!("{} 掉线了", p.name);
            }
        }
        self.refresh_reveal();
    }

    /// 提交本曲分数。
    pub fn submit(&mut self, peer: u64, score: u32) -> Result<(), String> {
        if self.phase != Phase::Songs {
            return Err("现在不是交分阶段".into());
        }
        if self.revealed {
            return Err("本曲已经揭晓了".into());
        }
        if score > MAX_SCORE {
            return Err(format!("分数不能超过 {MAX_SCORE}"));
        }
        let cursor = self.cursor;
        let player = self.players.iter_mut().find(|p| p.peer == peer).ok_or_else(|| "你不在这个房间里".to_string())?;
        if player.scores.get(cursor).copied().flatten().is_some() {
            return Err("本曲已经交过了".into());
        }
        if let Some(slot) = player.scores.get_mut(cursor) {
            *slot = Some(score);
        }
        self.refresh_reveal();
        Ok(())
    }

    /// 房主从曲池里抽赛曲、开赛。人数不限（一个人也能开，用来试）。
    pub fn start(&mut self) -> Result<(), String> {
        if self.phase != Phase::Lobby {
            return Err("已经在比赛里了".into());
        }
        if self.pool.is_empty() {
            return Err("曲池是空的".into());
        }
        let mut indices = (0..self.pool.len()).collect::<Vec<_>>();
        let take = self.song_count.min(indices.len());
        // 自带的洗牌：不引 rand，字节数也够（曲池几十上百首）
        for i in (1..indices.len()).rev() {
            let j = (self.next_rand() as usize) % (i + 1);
            indices.swap(i, j);
        }
        self.songs = indices.into_iter().take(take).map(|i| self.pool[i].clone()).collect();
        self.song_count = self.songs.len();
        self.cursor = 0;
        self.revealed = false;
        self.phase = Phase::Songs;
        for p in &mut self.players {
            p.scores = vec![None; self.song_count];
        }
        self.message = format!("开赛：{} 首曲目，第一首开始", self.songs.len());
        Ok(())
    }

    /// 房主点「下一首 / 揭晓」。
    ///
    /// 没交齐时这一下是「强行揭晓」（未交的人本曲记 0）；已揭晓时进下一首；
    /// 最后一首之后再点就结算排名。
    pub fn next(&mut self) -> Result<(), String> {
        match self.phase {
            Phase::Lobby => Err("还没开始比赛".into()),
            Phase::Songs if !self.revealed => {
                self.revealed = true;
                self.message = "房主提前揭晓：没交的人本曲按未上榜算".into();
                Ok(())
            }
            Phase::Songs => {
                let next = self.cursor + 1;
                if next >= self.songs.len() {
                    self.cursor = self.songs.len();
                    self.phase = Phase::Final;
                    self.message = "全部打完，看总分排名".into();
                } else {
                    self.cursor = next;
                    self.revealed = false;
                    self.message = format!("第 {} 首开始", next + 1);
                }
                Ok(())
            }
            Phase::Final => Err("已经结束了，点「再来一局」".into()),
        }
    }

    /// 房主「再来一局」：人留在房里，曲池重抽（还是这批曲子），分数清零。
    pub fn again(&mut self) -> Result<(), String> {
        self.cursor = 0;
        self.revealed = false;
        self.phase = Phase::Lobby;
        self.songs.clear();
        for p in &mut self.players {
            p.scores = vec![None; self.song_count];
        }
        self.message = "新一局：房主点「开始比赛」重抽曲目".into();
        Ok(())
    }

    /// 全员交齐就自动揭晓。
    fn refresh_reveal(&mut self) {
        if self.phase != Phase::Songs || self.revealed {
            return;
        }
        let cursor = self.cursor;
        let online = self.players.iter().filter(|p| p.online).collect::<Vec<_>>();
        if online.is_empty() {
            return;
        }
        if online.iter().all(|p| p.scores.get(cursor).copied().flatten().is_some()) {
            self.revealed = true;
            self.message = "全员交齐，本曲榜已揭晓".into();
        }
    }

    /// 已计入的本曲数（揭晓过几首）。
    fn counted(&self) -> usize {
        let upto = self.cursor.min(self.songs.len());
        if self.revealed && self.phase == Phase::Songs {
            (upto + 1).min(self.songs.len())
        } else {
            upto
        }
    }

    /// 某人的（总分，单曲最高）。
    fn sum_of(&self, player: &Player) -> (u32, u32) {
        let mut total = 0u32;
        let mut best = 0u32;
        for score in player.scores.iter().take(self.counted()).flatten() {
            total = total.saturating_add(*score);
            best = best.max(*score);
        }
        (total, best)
    }

    /// 排名：总分降序，同分比单曲最高，再同就并列。
    fn standing(&self) -> Vec<(usize, u32, u32)> {
        let mut rows = self
            .players
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let (total, best) = self.sum_of(p);
                (i, total, best)
            })
            .collect::<Vec<_>>();
        rows.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| b.2.cmp(&a.2))
                .then_with(|| self.players[a.0].name.cmp(&self.players[b.0].name))
        });
        rows
    }

    /// 打包快照。`me` 是观看者在 `players` 里的下标（客机不知道自己的下标，
    /// 传 None，界面按昵称认自己）。
    pub fn snapshot(&self, me: Option<usize>) -> RoomState {
        let standing = self.standing();
        let mut rows: Vec<RankRow> = Vec::with_capacity(standing.len());
        let mut rank = 1usize;
        let mut prev: Option<(u32, u32)> = None;
        for (pos, (index, total, best)) in standing.iter().copied().enumerate() {
            let key = (total, best);
            if let Some(prev_key) = prev {
                if prev_key != key {
                    rank = pos + 1;
                }
            }
            prev = Some(key);
            let player = &self.players[index];
            let score = if self.revealed && self.phase == Phase::Songs {
                player.scores.get(self.cursor).copied().flatten()
            } else {
                None
            };
            rows.push(RankRow {
                name: player.name.clone(),
                online: player.online,
                submitted: player.scores.get(self.cursor).copied().flatten().is_some(),
                score,
                total,
                best,
                rank,
                me: me == Some(index),
            });
        }
        let submitted = self
            .players
            .iter()
            .filter(|p| p.online && p.scores.get(self.cursor).copied().flatten().is_some())
            .count();
        RoomState {
            phase: self.phase,
            room: self.room.clone(),
            code: self.code.clone(),
            capacity: self.capacity,
            song_count: self.song_count,
            pool_size: self.pool.len(),
            songs: self.songs.clone(),
            cursor: self.cursor,
            revealed: self.revealed,
            online: self.online_count(),
            submitted,
            rows,
            host_name: self.host_name(),
            message: self.message.clone(),
        }
    }

    /// 内部动作用：本地直接投递一个 `Act`（房主自己交分也走这条）。
    pub fn apply(&mut self, peer: u64, act: Act) -> Result<(), String> {
        match act {
            Act::Submit { score } => self.submit(peer, score),
        }
    }

    fn next_rand(&mut self) -> u64 {
        self.rng = self
            .rng
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.rng >> 33
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(title: &str) -> Song {
        Song { title: title.into(), diff: "IN".into(), level: "15.0".into() }
    }

    fn room(songs: usize, count: usize) -> Room {
        let pool = (0..songs).map(|i| song(&format!("曲{i}"))).collect();
        Room::new("1234", "code", pool, count, "房主")
    }

    #[test]
    fn join_up_to_capacity() {
        let mut room = room(5, 1);
        for i in 1..MAX_PLAYERS as u64 {
            room.join(i, &format!("玩家{i}")).unwrap();
        }
        assert_eq!(room.snapshot(None).rows.len(), MAX_PLAYERS);
        assert!(room.join(99, "多余的人").is_err());
    }

    #[test]
    fn duplicate_name_gets_suffix() {
        let mut room = room(5, 1);
        room.join(1, "洛").unwrap();
        room.join(2, "洛").unwrap();
        let names = room.snapshot(None).rows.iter().map(|r| r.name.clone()).collect::<Vec<_>>();
        assert!(names.contains(&"洛".to_string()));
        assert!(names.contains(&"洛 2".to_string()));
    }

    #[test]
    fn cannot_join_after_start() {
        let mut room = room(5, 2);
        room.join(1, "甲").unwrap();
        room.start().unwrap();
        assert!(room.join(2, "迟到的").is_err());
    }

    #[test]
    fn submit_rules() {
        let mut room = room(5, 1);
        room.join(1, "甲").unwrap();
        assert!(room.submit(1, 100).is_err(), "还没开赛不能交分");
        room.start().unwrap();
        room.submit(1, 900_000).unwrap();
        assert!(room.submit(1, 800_000).is_err(), "同一曲不能交两次");
        assert!(room.submit(1, 1_000_001).is_err(), "分数越界");
        assert!(room.submit(7, 100).is_err(), "不认识的人");
    }

    #[test]
    fn auto_reveal_when_all_in() {
        // 房主自己也是一名玩家，他交了才算交齐
        let mut room = room(5, 1);
        room.join(1, "甲").unwrap();
        room.join(2, "乙").unwrap();
        room.start().unwrap();
        room.submit(1, 950_000).unwrap();
        room.submit(2, 940_000).unwrap();
        assert!(!room.snapshot(None).revealed, "房主还没交，不能揭晓");
        room.submit(0, 900_000).unwrap();
        let st = room.snapshot(None);
        assert!(st.revealed);
        let scores = st.rows.iter().filter_map(|r| r.score).collect::<Vec<_>>();
        assert_eq!(scores.iter().max(), Some(&950_000));
        assert_eq!(scores.len(), 3);
    }

    #[test]
    fn offline_player_does_not_block() {
        let mut room = room(5, 1);
        room.join(1, "甲").unwrap();
        room.join(2, "乙").unwrap();
        room.start().unwrap();
        room.leave(2);
        room.submit(1, 900_000).unwrap();
        room.submit(0, 800_000).unwrap();
        assert!(room.snapshot(None).revealed, "掉线的人不该挡着揭晓");
    }

    #[test]
    fn ranking_by_total_then_best() {
        let mut room = room(6, 2);
        room.join(1, "甲").unwrap();
        room.join(2, "乙").unwrap();
        room.join(3, "丙").unwrap();
        room.start().unwrap();
        // 第一首：甲 90 万，乙 95 万，丙 95 万（房主不交，靠房主提前揭晓）
        room.submit(1, 900_000).unwrap();
        room.submit(2, 950_000).unwrap();
        room.submit(3, 950_000).unwrap();
        room.next().unwrap(); // 提前揭晓
        room.next().unwrap(); // 进第二首
        // 第二首：甲 100 万追平总分，但单曲最高更高 → 甲第一
        room.submit(1, 1_000_000).unwrap();
        room.submit(2, 950_000).unwrap();
        room.submit(3, 900_000).unwrap();
        room.next().unwrap(); // 提前揭晓
        room.next().unwrap(); // 只剩两首 → 结算
        assert_eq!(room.phase, Phase::Final);
        let st = room.snapshot(None);
        assert_eq!(st.rows[0].name, "甲");
        assert_eq!(st.rows[0].total, 1_900_000);
        assert_eq!(st.rows[0].best, 1_000_000);
        assert_eq!(st.rows[0].rank, 1);
        assert_eq!(st.rows[1].name, "乙"); // 同为 190 万，单曲最高只有 95 万
        assert_eq!(st.rows[1].total, 1_900_000);
        assert_eq!(st.rows[1].rank, 2);
        assert_eq!(st.rows[2].name, "丙");
        assert_eq!(st.rows[2].rank, 3);
        assert_eq!(st.rows[3].total, 0, "没交分的房主垫底");
    }

    #[test]
    fn force_reveal_then_final() {
        let mut room = room(4, 1);
        room.join(1, "甲").unwrap();
        room.start().unwrap();
        room.submit(0, 800_000).unwrap();
        assert!(!room.snapshot(None).revealed);
        room.next().unwrap(); // 强行揭晓
        assert!(room.snapshot(None).revealed);
        room.next().unwrap(); // 只有一首 → 结算
        assert_eq!(room.phase, Phase::Final);
        assert!(room.next().is_err());
    }

    #[test]
    fn again_keeps_players() {
        let mut room = room(4, 1);
        room.join(1, "甲").unwrap();
        room.start().unwrap();
        room.submit(0, 800_000).unwrap();
        room.submit(1, 700_000).unwrap();
        room.next().unwrap(); // 全员交齐已自动揭晓 → 直接结算
        assert_eq!(room.phase, Phase::Final);
        room.again().unwrap();
        let st = room.snapshot(None);
        assert_eq!(st.phase, Phase::Lobby);
        assert_eq!(st.rows.len(), 2, "人留着");
        assert!(st.rows.iter().all(|r| r.total == 0));
    }

    #[test]
    fn me_marked_for_viewer() {
        let mut room = room(4, 1);
        room.join(1, "甲").unwrap();
        let st = room.snapshot(Some(1));
        assert_eq!(st.mine().map(|r| r.name.clone()), Some("甲".to_string()));
    }

    #[test]
    fn song_count_clamped_and_sampled() {
        let mut room = room(3, 99);
        assert_eq!(room.song_count, MAX_SONGS);
        room.start().unwrap();
        assert_eq!(room.snapshot(None).songs.len(), 3, "曲池只有 3 首就只抽 3 首");
    }
}
