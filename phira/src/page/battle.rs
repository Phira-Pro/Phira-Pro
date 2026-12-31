//! 联机对战页面：建房 / 加入 / 挑曲池 / 多人计分赛，全部在游戏内完成，不用网页。
//!
//! 规模对齐 Phira 本家：一房最多 32 人。赛制是最直白的计分赛——房主从本地曲库里
//! 挑出曲池（逐首勾掉不想用的），开赛后随机抽 N 首，逐曲打、逐曲交分；本曲全员
//! 交齐自动揭晓榜面，全部打完按总分排名（同分比单曲最高分）。
//!
//! 传输层是内置的 iroh 穿透（见 `crate::netplay::transport`）：玩家之间靠一串连接码
//! 互相认，房主不用配端口映射，也不用装 SakuraFrp 之类的外部工具。
use super::{
    management::{card, card_header, row_title, PANEL},
    settings::{item_row_h, right_rect},
    Page, SharedState,
};
use crate::netplay::{
    protocol::{Act, Hello, Phase, RoomState, Song, MAX_SCORE},
    room::{Room, HOST_PEER},
    transport::{self, Event, Net},
};
use anyhow::Result;
use inputbox::InputBox;
use macroquad::prelude::*;
use prpr::{
    ext::RectExt,
    scene::{request_input, take_input},
    ui::{DRectButton, Scroll, Ui},
};
use std::borrow::Cow;

/// 当前页面在哪一步。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// 大厅：建房 / 加入。
    Lobby,
    /// 房主挑曲池：本地曲库里勾掉不想用的。
    Picking,
    /// 房间内：等人 / 逐曲交分 / 排名。
    Room,
}

/// 本地曲库里的一首（曲池的最小单位就是「曲名 + 难度」）。
struct Entry {
    song: Song,
    /// 本地谱面路径，房主才用得上；后面接「自动上报成绩」要靠它认谱。
    #[allow(dead_code)]
    local_path: Option<String>,
    /// 是否放进本次曲池。
    chosen: bool,
}

/// 一行要画的东西（渲染前先算好，避免在滚动闭包里再借 `self`）。
struct Line {
    title: String,
    sub: String,
    label: String,
    highlight: bool,
}

impl Line {
    fn new(title: impl Into<String>, sub: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            sub: sub.into(),
            label: String::new(),
            highlight: false,
        }
    }

    fn with_label(mut self, label: impl Into<String>, highlight: bool) -> Self {
        self.label = label.into();
        self.highlight = highlight;
        self
    }
}

/// 房间页要画的一屏数据，全部在闭包外算好。
struct RoomView {
    name: String,
    sub: String,
    head: Vec<Line>,
    board: Vec<Line>,
    current: Option<Line>,
    can_submit: bool,
    can_start: bool,
    can_next: bool,
    can_again: bool,
    start_label: String,
    next_label: String,
}

/// 房主能推动的三种动作。
#[derive(Clone, Copy)]
enum HostAction {
    Start,
    Next,
    Again,
}

pub struct BattlePage {
    stage: Stage,
    nickname: String,
    join_code: String,
    /// 房主本地曲库（进入挑曲池时从 `SharedState.charts_local` 拉一次）。
    entries: Vec<Entry>,
    loaded: bool,
    /// 一局打几首（1 / 3 / 5 / 7 循环）。
    song_count: usize,
    scroll: Scroll,
    nick_btn: DRectButton,
    host_btn: DRectButton,
    join_btn: DRectButton,
    /// 挑曲池页：全加入 / 全不选 / 曲数 / 开房 / 返回。
    all_btn: DRectButton,
    none_btn: DRectButton,
    count_btn: DRectButton,
    confirm_btn: DRectButton,
    back_btn: DRectButton,
    /// 房间页：开始 / 下一首 / 交分 / 再来一局 / 断开。
    start_btn: DRectButton,
    next_btn: DRectButton,
    submit_btn: DRectButton,
    again_btn: DRectButton,
    leave_btn: DRectButton,
    rows: Vec<DRectButton>,
    net: Option<Net>,
    /// 房主那台机器持有的权威状态机。
    room: Option<Room>,
    /// 客机收到的快照。
    remote: Option<Box<RoomState>>,
    notice: Option<String>,
}

impl BattlePage {
    pub fn new() -> Self {
        Self {
            stage: Stage::Lobby,
            nickname: "我".into(),
            join_code: String::new(),
            entries: vec![],
            loaded: false,
            song_count: 3,
            scroll: Scroll::new(),
            nick_btn: DRectButton::new(),
            host_btn: DRectButton::new(),
            join_btn: DRectButton::new(),
            all_btn: DRectButton::new(),
            none_btn: DRectButton::new(),
            count_btn: DRectButton::new(),
            confirm_btn: DRectButton::new(),
            back_btn: DRectButton::new(),
            start_btn: DRectButton::new(),
            next_btn: DRectButton::new(),
            submit_btn: DRectButton::new(),
            again_btn: DRectButton::new(),
            leave_btn: DRectButton::new(),
            rows: vec![],
            net: None,
            room: None,
            remote: None,
            notice: None,
        }
    }

    /// 拉一次本地曲库。曲目名 + 难度 + 定数都从谱面自带信息里取。
    fn load_library(&mut self, s: &mut SharedState) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        let mut entries = s
            .charts_local
            .iter()
            .map(|chart| {
                let info = &chart.info;
                Entry {
                    song: Song {
                        title: info.name.clone(),
                        diff: info.level.clone(),
                        level: if info.difficulty > 0. {
                            format!("{}", info.difficulty)
                        } else {
                            String::new()
                        },
                    },
                    local_path: chart.local_path.clone(),
                    chosen: true,
                }
            })
            .collect::<Vec<_>>();
        entries.sort_by(|a, b| {
            b.song
                .title
                .cmp(&a.song.title)
                .then_with(|| a.song.diff.cmp(&b.song.diff))
        });
        self.entries = entries;
        if self.entries.is_empty() {
            self.notice = Some("本地曲库是空的：先在谱面库导入或下载谱面，再来建房".into());
        } else {
            self.notice = None;
        }
    }

    /// 勾进曲池的数量。
    fn chosen_count(&self) -> usize {
        self.entries.iter().filter(|entry| entry.chosen).count()
    }

    /// 当前要画的状态：房主本地算，客机用收到的快照。
    fn view(&self) -> Option<Box<RoomState>> {
        if let Some(room) = &self.room {
            Some(Box::new(room.snapshot(Some(0))))
        } else {
            self.remote.clone()
        }
    }

    /// 我是房主吗。
    fn is_host(&self) -> bool {
        self.room.is_some()
    }

    /// 把权威状态广播给全部客机（客机视角：不标 `me`，各自按昵称认自己）。
    fn sync_peer(&self) {
        if let (Some(room), Some(net)) = (&self.room, &self.net) {
            net.push_state(&room.snapshot(None));
        }
    }

    /// 交本曲分数：房主走本地状态机，客机走网络。
    fn submit_score(&mut self, score: u32) {
        match &mut self.room {
            Some(room) => {
                if let Err(err) = room.apply(HOST_PEER, Act::Submit { score }) {
                    self.notice = Some(err);
                }
                self.sync_peer();
            }
            None => {
                if let Some(net) = &self.net {
                    net.submit(score);
                }
                self.notice = Some("已提交，等房主揭晓".into());
            }
        }
    }

    /// 房主动作（开始 / 下一首 / 再来一局），客机点上会被拒。
    fn host_action(&mut self, action: HostAction) {
        let room = match &mut self.room {
            Some(room) => room,
            None => {
                self.notice = Some("只有房主能推动比赛".into());
                return;
            }
        };
        let result = match action {
            HostAction::Start => room.start(),
            HostAction::Next => room.next(),
            HostAction::Again => room.again(),
        };
        if let Err(err) = result {
            self.notice = Some(err);
        }
        self.sync_peer();
    }

    /// 开房：起内置穿透端点 + 用勾好的本地曲池建房间。
    fn start_host(&mut self) {
        let pool = self
            .entries
            .iter()
            .filter(|entry| entry.chosen)
            .map(|entry| entry.song.clone())
            .collect::<Vec<_>>();
        if pool.is_empty() {
            self.notice = Some("曲池是空的：至少留一首在曲池里".into());
            return;
        }
        match transport::start_host() {
            Ok(net) => {
                let code = net.code.clone();
                let short = code.chars().rev().take(4).collect::<String>().to_uppercase();
                self.room = Some(Room::new(short, code, pool, self.song_count, self.nickname.clone()));
                self.net = Some(net);
                self.stage = Stage::Room;
                self.notice = Some("房间已开：把连接码发给朋友，人齐了点「开始比赛」".into());
            }
            Err(err) => self.notice = Some(format!("{err:#}")),
        }
    }

    fn ensure_rows(&mut self, count: usize) {
        if self.rows.len() != count {
            self.rows = (0..count).map(|_| DRectButton::new()).collect();
        }
    }

    fn reset_session(&mut self) {
        self.net = None;
        self.room = None;
        self.remote = None;
        self.notice = None;
        self.stage = Stage::Lobby;
    }

    /// 换档曲数：1 → 3 → 5 → 7 → 1。
    fn cycle_song_count(&mut self) {
        self.song_count = match self.song_count {
            1 => 3,
            3 => 5,
            5 => 7,
            _ => 1,
        };
    }
}

impl Page for BattlePage {
    fn label(&self) -> Cow<'static, str> {
        "联机对战".into()
    }

    fn update(&mut self, s: &mut SharedState) -> Result<()> {
        self.scroll.update(s.t);
        if let Some((id, text)) = take_input() {
            match id.as_str() {
                "battle_nick" => {
                    let name = text.trim();
                    if !name.is_empty() {
                        self.nickname = name.chars().take(16).collect();
                    }
                }
                "battle_code" => {
                    self.join_code = text.trim().to_string();
                    if !self.join_code.is_empty() {
                        match transport::start_guest(
                            &self.join_code,
                            Hello {
                                name: self.nickname.clone(),
                            },
                        ) {
                            Ok(net) => {
                                self.net = Some(net);
                                self.stage = Stage::Room;
                                self.notice = Some("正在穿透连接…".into());
                            }
                            Err(err) => self.notice = Some(format!("{err:#}")),
                        }
                    }
                }
                "battle_score" => {
                    match text
                        .trim()
                        .parse::<u32>()
                        .ok()
                        .filter(|score| *score <= MAX_SCORE)
                    {
                        Some(score) => self.submit_score(score),
                        None => self.notice = Some(format!("分数要填 0 ~ {MAX_SCORE} 的数字")),
                    }
                }
                _ => {}
            }
        }

        let events = match &self.net {
            Some(net) => net.poll(),
            None => Vec::new(),
        };
        let mut changed = false;
        for event in events {
            match event {
                Event::Join { peer, name } => {
                    let mut reject = None;
                    if let Some(room) = &mut self.room {
                        match room.join(peer, &name) {
                            Ok(_) => changed = true,
                            Err(err) => reject = Some(err),
                        }
                    }
                    if let (Some(why), Some(net)) = (reject, &self.net) {
                        net.reject(peer, why.clone());
                        self.notice = Some(why);
                    }
                }
                Event::Act { peer, act } => {
                    if let Some(room) = &mut self.room {
                        // 对方点太快/状态不同步时忽略，下一条快照会纠正
                        if let Err(err) = room.apply(peer, act) {
                            tracing::debug!("联机动作被拒：{err}");
                        }
                        changed = true;
                    }
                }
                Event::Left { peer } => {
                    if let Some(room) = &mut self.room {
                        room.leave(peer);
                        changed = true;
                    }
                }
                Event::State(state) => {
                    self.remote = Some(state);
                    self.notice = None;
                    changed = true;
                }
                Event::Failed(msg) => {
                    self.notice = Some(msg);
                    self.net = None;
                    self.stage = Stage::Lobby;
                }
            }
        }
        if changed {
            self.sync_peer();
        }

        let count = match self.stage {
            Stage::Picking => self.entries.len(),
            _ => 0,
        };
        self.ensure_rows(count);
        Ok(())
    }

    fn touch(&mut self, touch: &Touch, s: &mut SharedState) -> Result<bool> {
        if self.scroll.touch(touch, s.t) {
            return Ok(true);
        }
        if !self.scroll.contains(touch) {
            return Ok(false);
        }
        if self.nick_btn.touch(touch, s.t) {
            request_input("battle_nick", InputBox::new().default_text(&self.nickname).title("联机昵称"));
            return Ok(true);
        }

        match self.stage {
            Stage::Lobby => {
                if self.host_btn.touch(touch, s.t) {
                    self.load_library(s);
                    self.stage = Stage::Picking;
                    return Ok(true);
                }
                if self.join_btn.touch(touch, s.t) {
                    request_input("battle_code", InputBox::new().default_text(&self.join_code).title("连接码"));
                    return Ok(true);
                }
                if self.count_btn.touch(touch, s.t) {
                    self.cycle_song_count();
                    return Ok(true);
                }
                Ok(false)
            }
            Stage::Picking => {
                if self.back_btn.touch(touch, s.t) {
                    self.stage = Stage::Lobby;
                    return Ok(true);
                }
                if self.all_btn.touch(touch, s.t) {
                    for entry in &mut self.entries {
                        entry.chosen = true;
                    }
                    return Ok(true);
                }
                if self.none_btn.touch(touch, s.t) {
                    for entry in &mut self.entries {
                        entry.chosen = false;
                    }
                    return Ok(true);
                }
                if self.count_btn.touch(touch, s.t) {
                    self.cycle_song_count();
                    return Ok(true);
                }
                if self.confirm_btn.touch(touch, s.t) {
                    self.start_host();
                    return Ok(true);
                }
                // 点一首曲子：加入 / 不加入 来回切
                for (i, button) in self.rows.iter_mut().enumerate() {
                    if button.touch(touch, s.t) {
                        if let Some(entry) = self.entries.get_mut(i) {
                            entry.chosen = !entry.chosen;
                        }
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            Stage::Room => {
                if self.start_btn.touch(touch, s.t) {
                    self.host_action(HostAction::Start);
                    return Ok(true);
                }
                if self.next_btn.touch(touch, s.t) {
                    self.host_action(HostAction::Next);
                    return Ok(true);
                }
                if self.submit_btn.touch(touch, s.t) {
                    request_input("battle_score", InputBox::new().title("本曲分数"));
                    return Ok(true);
                }
                if self.again_btn.touch(touch, s.t) {
                    self.host_action(HostAction::Again);
                    return Ok(true);
                }
                if self.leave_btn.touch(touch, s.t) {
                    self.reset_session();
                    return Ok(true);
                }
                Ok(false)
            }
        }
    }

    fn render(&mut self, ui: &mut Ui, s: &mut SharedState) -> Result<()> {
        let t = s.t;
        s.render_fader(ui, |ui| self.render_inner(ui, t));
        Ok(())
    }
}

impl BattlePage {
    /// 挑曲池页的行数据。
    fn pick_lines(&self) -> Vec<Line> {
        self.entries
            .iter()
            .map(|entry| {
                let sub = match (entry.song.diff.as_str(), entry.song.level.as_str()) {
                    ("", "") => String::new(),
                    (diff, "") => diff.to_string(),
                    ("", level) => level.to_string(),
                    (diff, level) => format!("{diff} {level}"),
                };
                Line::new(entry.song.title.clone(), sub).with_label(
                    if entry.chosen { "已加入" } else { "已排除" },
                    entry.chosen,
                )
            })
            .collect()
    }

    /// 房间页的一屏内容。
    fn room_view(&self, st: &RoomState) -> RoomView {
        let is_host = self.is_host();
        // 房主快照里带 me 标记；客机快照不标，按昵称认自己
        let mine = if is_host {
            st.mine().map(|row| row.name.clone())
        } else {
            st.rows
                .iter()
                .find(|row| row.name == self.nickname)
                .map(|row| row.name.clone())
        };
        let my_row = mine
            .as_ref()
            .and_then(|name| st.rows.iter().find(|row| &row.name == name));

        let mut head = Vec::new();
        head.push(Line::new(
            "房间",
            format!(
                "{} · 在线 {}/{} 人 · 一局 {} 首 · 曲池 {} 首",
                st.room, st.online, st.capacity, st.song_count, st.pool_size
            ),
        ));
        head.push(Line::new(
            "阶段",
            match st.phase {
                Phase::Lobby => format!("{}(人齐了房主点「开始比赛」就开抽)", st.phase.text()),
                Phase::Songs => format!(
                    "{} · 第 {} / {} 首 · 已交 {} / {}",
                    st.phase.text(),
                    (st.cursor + 1).min(st.song_count),
                    st.song_count,
                    st.submitted,
                    st.online
                ),
                Phase::Final => format!("{} · 全部 {} 首打完", st.phase.text(), st.song_count),
            },
        ));
        if !st.songs.is_empty() {
            head.push(Line::new(
                "赛曲",
                st.songs
                    .iter()
                    .enumerate()
                    .map(|(i, song)| {
                        if i == st.cursor && st.phase == Phase::Songs {
                            format!("▶{}", song.label())
                        } else {
                            song.label()
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("　·　"),
            ));
        }

        let mut board = Vec::new();
        for row in &st.rows {
            let is_me = mine.as_ref() == Some(&row.name);
            let title = if is_me {
                format!("{}. {}（我）", row.rank, row.name)
            } else if row.online {
                format!("{}. {}", row.rank, row.name)
            } else {
                format!("{}. {}（离线）", row.rank, row.name)
            };
            let this = match (row.score, row.submitted) {
                (Some(score), _) => format!("本曲 {score}"),
                (None, true) => "本曲 已交".to_string(),
                (None, false) => "本曲 未交".to_string(),
            };
            board.push(Line::new(title, format!("{this}　总分 {}　最高 {}", row.total, row.best)));
        }

        let current = st.current().map(|song| {
            let sub = if st.revealed {
                "本曲榜已揭晓".to_string()
            } else if my_row.map(|row| row.submitted).unwrap_or(false) {
                "已交，等其他人".to_string()
            } else {
                "打完把结算分数填进来；全员交齐才揭晓".to_string()
            };
            Line::new(song.label(), sub)
        });

        let can_submit =
            st.phase == Phase::Songs && !st.revealed && !my_row.map(|row| row.submitted).unwrap_or(false);
        let can_start = is_host && st.phase == Phase::Lobby;
        let can_next = is_host && st.phase == Phase::Songs;
        let can_again = is_host && st.phase == Phase::Final;
        let start_label = format!("开始比赛（{} 首）", st.song_count);
        let next_label = if st.revealed { "下一首" } else { "提前揭晓" }.to_string();

        RoomView {
            name: mine.unwrap_or_else(|| self.nickname.clone()),
            sub: format!("连接码：{}", st.code),
            head,
            board,
            current,
            can_submit,
            can_start,
            can_next,
            can_again,
            start_label,
            next_label,
        }
    }

    fn render_inner(&mut self, ui: &mut Ui, t: f32) {
        let a = ui.content_rect().feather(-0.015);
        ui.fill_rect(a, PANEL);
        self.scroll.size((a.w, a.h));

        // 全部数据先在闭包外算好（滚动闭包里只借字段，不能再借整个 self）
        let stage = self.stage;
        let nickname = self.nickname.clone();
        let join_code_empty = self.join_code.is_empty();
        let song_count = self.song_count;
        let notice = self.notice.clone();
        let chosen = self.chosen_count();
        let total = self.entries.len();
        let pick_lines = if stage == Stage::Picking {
            self.pick_lines()
        } else {
            vec![]
        };
        let view = self.view().map(|st| self.room_view(&st));

        ui.scope(|ui| {
            ui.dx(a.x);
            ui.dy(a.y);
            self.scroll.render(ui, |ui| {
                let w = a.w;
                let rr = right_rect(w);
                let mut height = 0.;
                macro_rules! row { ($($body:tt)*) => {{ $($body)* ui.dy(item_row_h()); height += item_row_h(); }}; }

                match stage {
                    Stage::Lobby => {
                        row! {
                            row_title(ui, "联机对战", Some("内置穿透：你建房后把连接码发给朋友，最多 32 人同房，全程在游戏里打，不用网页也不用装第三方工具"), 0.86);
                            self.nick_btn.render_text(ui, rr, t, nickname.as_str(), 0.42, false);
                        }
                        row! {
                            row_title(ui, "开房", Some("曲池直接取你本地曲库，下一步可以逐首勾掉不想用的"), rr.x);
                            self.host_btn.render_text(ui, rr, t, "创建房间", 0.42, false);
                        }
                        row! {
                            row_title(ui, "加入", Some("粘好友给你的连接码（一长串十六进制）"), rr.x);
                            self.join_btn.render_text(ui, rr, t, if join_code_empty { "输入连接码" } else { "重输连接码" }, 0.42, false);
                        }
                        let count_hint = format!("一局打 {song_count} 首，开赛时从曲池随机抽");
                        row! {
                            row_title(ui, "曲数", Some(count_hint.as_str()), rr.x);
                            self.count_btn.render_text(ui, rr, t, "换", 0.42, false);
                        }
                        if let Some(n) = &notice {
                            row! {
                                row_title(ui, "提示", Some(n.as_str()), 0.86);
                            }
                        }
                        ui.dy(0.025);
                        height += 0.025;
                        card(ui, w, item_row_h() * 3.2, false);
                        row! {
                            card_header(ui, "赛制", "多人计分赛", "最多 32 人同房，开赛随机抽曲，逐曲各自打、逐曲填结算分", rr.x);
                        }
                        row! {
                            row_title(ui, "揭晓", Some("本曲全员交齐自动揭晓榜面（在此之前看不到别人的分）；房主也能提前揭晓，没交的按未上榜算"), 0.86);
                        }
                        row! {
                            row_title(ui, "排名", Some("全部曲目打完按总分排名；总分相同比单曲最高分；再相同则并列"), 0.86);
                        }
                        row! {
                            row_title(ui, "曲池", Some("曲池由房主本地曲库决定，客机不需要有同样的谱面"), 0.86);
                        }
                    }
                    Stage::Picking => {
                        row! {
                            row_title(ui, format!("曲池：已加入 {chosen} / 共 {total} 首").as_str(), Some("点一首曲子切换加入/排除；只有加入的才会被抽进比赛"), 0.86);
                            self.nick_btn.render_text(ui, rr, t, nickname.as_str(), 0.42, false);
                        }
                        row! {
                            row_title(ui, "批量", Some("本地曲库全在列表里，按曲名 + 难度区分"), rr.x);
                            self.all_btn.render_text(ui, rr, t, "全加入", 0.42, false);
                        }
                        row! {
                            row_title(ui, "清空", Some("先全排掉，再拣你要的几首"), rr.x);
                            self.none_btn.render_text(ui, rr, t, "全排除", 0.42, false);
                        }
                        row! {
                            row_title(ui, format!("曲数：一局 {song_count} 首").as_str(), Some("开赛时从曲池随机抽，抽不满就按曲池数量打"), rr.x);
                            self.count_btn.render_text(ui, rr, t, "换", 0.42, false);
                        }
                        for (i, line) in pick_lines.iter().enumerate() {
                            let button = match self.rows.get_mut(i) {
                                Some(button) => button,
                                None => continue,
                            };
                            row! {
                                row_title(ui, line.title.as_str(), Some(line.sub.as_str()), rr.x);
                                button.render_text(ui, rr, t, line.label.as_str(), 0.42, line.highlight);
                            }
                        }
                        if let Some(n) = &notice {
                            row! {
                                row_title(ui, "提示", Some(n.as_str()), 0.86);
                            }
                        }
                        row! {
                            row_title(ui, format!("开房（曲池 {chosen} 首）").as_str(), Some("确认后起穿透端点，拿到连接码发给朋友"), rr.x);
                            self.confirm_btn.render_text(ui, rr, t, "开房", 0.42, true);
                        }
                        row! {
                            row_title(ui, "返回", Some("回大厅，曲池选择会保留"), rr.x);
                            self.back_btn.render_text(ui, rr, t, "返回", 0.42, false);
                        }
                    }
                    Stage::Room => {
                        let view = match &view {
                            Some(view) => view,
                            None => {
                                row! {
                                    row_title(ui, "房间", Some("正在穿透连接…"), 0.86);
                                }
                                if let Some(n) = &notice {
                                    row! {
                                        row_title(ui, "提示", Some(n.as_str()), 0.86);
                                    }
                                }
                                return (w, height + 0.02);
                            }
                        };
                        row! {
                            card_header(ui, "房间", view.name.as_str(), view.sub.as_str(), rr.x);
                        }
                        for line in &view.head {
                            row! {
                                row_title(ui, line.title.as_str(), Some(line.sub.as_str()), 0.86);
                            }
                        }
                        if let Some(line) = &view.current {
                            row! {
                                row_title(ui, line.title.as_str(), Some(line.sub.as_str()), rr.x);
                                if view.can_submit {
                                    self.submit_btn.render_text(ui, rr, t, "填分数", 0.42, true);
                                }
                            }
                        }
                        if view.can_start {
                            row! {
                                row_title(ui, "开赛", Some("人齐了点这里：随机抽曲，第一首立刻开始"), rr.x);
                                self.start_btn.render_text(ui, rr, t, view.start_label.as_str(), 0.42, true);
                            }
                        }
                        if view.can_next {
                            row! {
                                row_title(ui, "推进", Some("本曲已揭晓就进下一首；还没揭晓点一下就是提前揭晓"), rr.x);
                                self.next_btn.render_text(ui, rr, t, view.next_label.as_str(), 0.42, true);
                            }
                        }
                        if view.can_again {
                            row! {
                                row_title(ui, "再来一局", Some("人留在房里，曲池沿用，分数清零"), rr.x);
                                self.again_btn.render_text(ui, rr, t, "再来一局", 0.42, true);
                            }
                        }
                        row! {
                            row_title(ui, format!("排名（{} 人）", view.board.len()).as_str(), Some("本曲分数揭晓后才显示；总分只算已揭晓的曲目"), 0.86);
                        }
                        for line in &view.board {
                            row! {
                                row_title(ui, line.title.as_str(), Some(line.sub.as_str()), 0.86);
                            }
                        }
                        if let Some(n) = &notice {
                            row! {
                                row_title(ui, "提示", Some(n.as_str()), 0.86);
                            }
                        }
                        row! {
                            row_title(ui, "退出", Some("断开会话回到大厅（比赛进行中要慎重）"), rr.x);
                            self.leave_btn.render_text(ui, rr, t, "断开", 0.42, false);
                        }
                    }
                }
                (w, height + 0.02)
            });
        });
    }
}
