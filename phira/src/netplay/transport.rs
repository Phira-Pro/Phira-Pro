//! 内置联机穿透：iroh 点对点直连（打洞）+ 中继兜底，一房最多 32 人。
//!
//! 玩家不用装任何第三方穿透工具、也不用配端口映射：房主点「开房」后拿到一串
//! 连接码（EndpointId），好友粘进「加入」即可。两端先经 n0 公共中继会合交换
//! 地址，随后用 QUIC NAT 穿透尝试直连（官方数据约九成能直连成功）；打洞失败
//! 的场景（对称 NAT、蜂窝网）自动退回中继转发，全程端到端加密，中继看不到内容。
//!
//! 选型理由：iroh 是 MIT / Apache-2.0 双许可，1.0 起 wire protocol 与 API 稳定，
//! 本身就是「给应用内嵌」设计的（官方有 Rust / Kotlin / Swift 绑定），比自己
//! 打包一份 frp 客户端稳——frp 需要一个公网服务端，而 iroh 自带打洞 + 公共中继。
//!
//! 拓扑是星形：房主持有权威状态机，每个客机各开一条 QUIC 连接（各自独立打洞），
//! 房主每次状态变化向全部客机广播一份快照。32 条连接对 iroh 属于常规负载。

use super::protocol::{decode, encode, Act, Hello, Msg, RoomState};
use anyhow::{anyhow, Context, Result};
use iroh::{
    endpoint::{presets, Connection},
    protocol::{AcceptError, ProtocolHandler, Router},
    Endpoint, EndpointAddr, EndpointId,
};
use std::{
    collections::HashMap,
    str::FromStr,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc, Mutex, OnceLock,
    },
    time::Duration,
};
use tokio::sync::mpsc::UnboundedSender;

/// 协议标识；协议不兼容时换掉它，避免两端版本错配刷出诡异状态。
/// v1 是两人 bp 赛，v2 改成多人计分赛，帧结构完全不同，必须分开。
pub const ALPN: &[u8] = b"phira/battle/2";

/// 拨号超时。
const CONNECT_TIMEOUT: Duration = Duration::from_secs(25);

/// 网络侧交给界面线程的事件。
#[derive(Debug)]
pub enum Event {
    /// 有人连进来了（房主侧）：拿到 peer id 和对方昵称。
    Join { peer: u64, name: String },
    /// 某个客机断线。
    Left { peer: u64 },
    /// 某个客机发来的动作。
    Act { peer: u64, act: Act },
    /// 房主推来的房间快照（客机侧）。
    State(Box<RoomState>),
    /// 传输层出错（客机侧连不上、被房主拒了等）。
    Failed(String),
}

/// 房主侧指令：往哪条连接写东西。
enum HostCmd {
    /// 发给某个客机。
    Send(u64, Msg),
    /// 广播给所有客机。
    Broadcast(Msg),
    /// 断开某个客机（拒绝进房时用）。
    Drop(u64),
}

/// 联机句柄：连接码 + 发送口 + 事件口。界面线程完全不碰异步。
pub struct Net {
    /// 分享给好友的连接码。
    pub code: String,
    /// 房主侧：广播/定向发送。
    cmd: Option<UnboundedSender<HostCmd>>,
    /// 客机侧：发给房主。
    to_host: Option<UnboundedSender<Msg>>,
    events: Receiver<Event>,
    endpoint: Option<Endpoint>,
    router: Option<Router>,
}

impl Net {
    /// 取走这段时间内的事件。
    pub fn poll(&self) -> Vec<Event> {
        self.events.try_iter().collect()
    }

    /// 客机发动作给房主。
    pub fn say(&self, act: Act) {
        if let Some(tx) = &self.to_host {
            let _ = tx.send(Msg::Act(act));
        }
    }

    /// 客机交分。
    pub fn submit(&self, score: u32) {
        self.say(Act::Submit { score });
    }

    /// 房主把房间快照广播给全部客机。
    pub fn push_state(&self, state: &RoomState) {
        if let Some(cmd) = &self.cmd {
            let _ = cmd.send(HostCmd::Broadcast(Msg::State(Box::new(state.clone()))));
        }
    }

    /// 房主拒绝某个客机（人满了、比赛已开始）。
    pub fn reject(&self, peer: u64, why: impl Into<String>) {
        if let Some(cmd) = &self.cmd {
            let _ = cmd.send(HostCmd::Send(peer, Msg::Rejected { why: why.into() }));
            let _ = cmd.send(HostCmd::Drop(peer));
        }
    }
}

impl Drop for Net {
    fn drop(&mut self) {
        if let Some(router) = self.router.take() {
            net_rt().spawn(async move {
                let _ = router.shutdown().await;
            });
        }
        if let Some(endpoint) = self.endpoint.take() {
            net_rt().spawn(async move {
                endpoint.close().await;
            });
        }
    }
}

/// 联机专用的 tokio 运行时：独立线程，不占用渲染线程的运行时，
/// 界面线程只在开房/加入时短暂 `block_on` 一下。
fn net_rt() -> &'static tokio::runtime::Runtime {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("phira-battle")
            .enable_all()
            .build()
            .expect("联机运行时创建失败")
    })
}

/// 客机写入口表：peer id → 该连接的写出队列。
type Peers = Arc<Mutex<HashMap<u64, UnboundedSender<Msg>>>>;

/// 房主侧：绑定端点、挂上接受器，返回连接码。
pub fn start_host() -> Result<Net> {
    let (endpoint, router, events, cmd) = net_rt().block_on(async {
        let endpoint = Endpoint::bind(presets::N0).await.context("绑定联机端点失败")?;
        let (ev_tx, ev_rx) = mpsc::channel::<Event>();
        let (cmd_tx, mut cmd_rx) = tokio::sync::mpsc::unbounded_channel::<HostCmd>();
        let peers: Peers = Arc::new(Mutex::new(HashMap::new()));
        let counter = Arc::new(AtomicU64::new(1));
        let router = Router::builder(endpoint.clone())
            .accept(
                ALPN,
                HostHandler {
                    events: ev_tx,
                    peers: peers.clone(),
                    counter,
                },
            )
            .spawn();
        // 端点上线（中继握手完成）后再对外报码，否则好友拿着码连不上。
        endpoint.online().await;

        let broadcasting = peers.clone();
        tokio::spawn(async move {
            while let Some(cmd) = cmd_rx.recv().await {
                match cmd {
                    HostCmd::Send(peer, msg) => {
                        if let Some(tx) = broadcasting.lock().ok().and_then(|g| g.get(&peer).cloned()) {
                            let _ = tx.send(msg);
                        }
                    }
                    HostCmd::Broadcast(msg) => {
                        if let Ok(g) = broadcasting.lock() {
                            for tx in g.values() {
                                let _ = tx.send(msg.clone());
                            }
                        }
                    }
                    HostCmd::Drop(peer) => {
                        if let Ok(mut g) = broadcasting.lock() {
                            g.remove(&peer);
                        }
                    }
                }
            }
        });
        Ok::<_, anyhow::Error>((endpoint, router, ev_rx, cmd_tx))
    })?;
    Ok(Net {
        code: endpoint.id().to_string(),
        cmd: Some(cmd),
        to_host: None,
        events,
        endpoint: Some(endpoint),
        router: Some(router),
    })
}

/// 客机侧：凭连接码拨号，握手成功后把事件流交给界面。
pub fn start_guest(code: &str, hello: Hello) -> Result<Net> {
    let id = EndpointId::from_str(code.trim()).map_err(|_| anyhow!("连接码格式不对，应是一长串十六进制"))?;
    let endpoint = net_rt().block_on(async { Endpoint::bind(presets::N0).await.context("绑定联机端点失败") })?;
    let (ev_tx, ev_rx) = mpsc::channel::<Event>();
    let (out_tx, mut out_rx) = tokio::sync::mpsc::unbounded_channel::<Msg>();
    let ep = endpoint.clone();

    // 握手放在后台做，界面先拿到句柄；结果通过事件回报。
    net_rt().spawn(async move {
        let conn = match tokio::time::timeout(CONNECT_TIMEOUT, ep.connect(EndpointAddr::from(id), ALPN)).await {
            Ok(Ok(conn)) => conn,
            Ok(Err(err)) => {
                let _ = ev_tx.send(Event::Failed(format!("连接失败：{err:#}")));
                return;
            }
            Err(_) => {
                let _ = ev_tx.send(Event::Failed("连接超时：确认对方房间还开着、连接码没抄错".into()));
                return;
            }
        };
        let (mut send, mut recv) = match conn.open_bi().await {
            Ok(pair) => pair,
            Err(err) => {
                let _ = ev_tx.send(Event::Failed(format!("开流失败：{err:#}")));
                return;
            }
        };
        if send.write_all(&encode(&Msg::Hello(hello))).await.is_err() {
            let _ = ev_tx.send(Event::Failed("握手失败".into()));
            return;
        }
        let writer = async {
            while let Some(msg) = out_rx.recv().await {
                if send.write_all(&encode(&msg)).await.is_err() {
                    break;
                }
            }
        };
        let reader = async {
            let mut buf = Vec::new();
            loop {
                match recv.read_chunk(64 * 1024).await {
                    Ok(Some(bytes)) => {
                        buf.extend_from_slice(&bytes);
                        while let Some(msg) = decode(&mut buf) {
                            match msg {
                                Msg::State(state) => {
                                    if ev_tx.send(Event::State(state)).is_err() {
                                        return;
                                    }
                                }
                                Msg::Rejected { why } => {
                                    let _ = ev_tx.send(Event::Failed(why));
                                    return;
                                }
                                _ => {}
                            }
                        }
                    }
                    Ok(None) => {
                        let _ = ev_tx.send(Event::Failed("房主关掉了房间".into()));
                        return;
                    }
                    Err(err) => {
                        let _ = ev_tx.send(Event::Failed(format!("{err:#}")));
                        return;
                    }
                }
            }
        };
        tokio::select! {
            _ = writer => {}
            _ = reader => {}
        }
    });

    Ok(Net {
        code: endpoint.id().to_string(),
        cmd: None,
        to_host: Some(out_tx),
        events: ev_rx,
        endpoint: Some(endpoint),
        router: None,
    })
}

#[derive(Debug)]
struct HostHandler {
    events: Sender<Event>,
    peers: Peers,
    counter: Arc<AtomicU64>,
}

impl ProtocolHandler for HostHandler {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        let (mut send, mut recv) = conn
            .accept_bi()
            .await
            .map_err(|err| AcceptError::from_boxed(Box::new(err)))?;
        let peer = self.counter.fetch_add(1, Ordering::Relaxed);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Msg>();

        let writer = async {
            while let Some(msg) = rx.recv().await {
                if send.write_all(&encode(&msg)).await.is_err() {
                    break;
                }
            }
        };
        let reader = async {
            let mut buf = Vec::new();
            let mut greeted = false;
            loop {
                match recv.read_chunk(64 * 1024).await {
                    Ok(Some(bytes)) => {
                        buf.extend_from_slice(&bytes);
                        while let Some(msg) = decode(&mut buf) {
                            match msg {
                                Msg::Hello(hello) if !greeted => {
                                    greeted = true;
                                    if let Ok(mut g) = self.peers.lock() {
                                        g.insert(peer, tx.clone());
                                    }
                                    if self
                                        .events
                                        .send(Event::Join {
                                            peer,
                                            name: hello.name,
                                        })
                                        .is_err()
                                    {
                                        return;
                                    }
                                }
                                Msg::Act(act) => {
                                    if self.events.send(Event::Act { peer, act }).is_err() {
                                        return;
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    Ok(None) => break,
                    Err(err) => {
                        let _ = self.events.send(Event::Failed(format!("{err:#}")));
                        break;
                    }
                }
            }
            if greeted {
                let _ = self.events.send(Event::Left { peer });
            }
            if let Ok(mut g) = self.peers.lock() {
                g.remove(&peer);
            }
        };
        tokio::select! {
            _ = writer => {}
            _ = reader => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 同一台机器上两端直连：房主开端点，客机凭码拨号，走一遍握手 + 动作。
    /// 需要能访问 n0 公共中继（离线环境会失败，属于预期）。
    #[test]
    #[ignore = "需要真实网络，离线环境跑不了"]
    fn host_guest_handshake() {
        let host = start_host().expect("房主端点应能起来");
        let guest = start_guest(&host.code, Hello { name: "好友".into() }).expect("客机应能拨号");
        let deadline = std::time::Instant::now() + Duration::from_secs(40);
        let mut joined = None;
        while std::time::Instant::now() < deadline && joined.is_none() {
            for ev in host.poll() {
                if let Event::Join { peer, name } = ev {
                    assert_eq!(name, "好友");
                    joined = Some(peer);
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let peer = joined.expect("房主没收到加入事件");
        guest.submit(123);
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        let mut got = false;
        while std::time::Instant::now() < deadline && !got {
            for ev in host.poll() {
                if let Event::Act { peer: p, act: Act::Submit { score } } = ev {
                    assert_eq!(p, peer);
                    assert_eq!(score, 123);
                    got = true;
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(got, "房主没收到动作");
    }
}
