use super::{
    protocol::Message,
    quic::{self, Link, Prepared},
    wire,
};
use crate::{identity::keys::Identity, ui::nightfall::ChatEvent};
use anyhow::{bail, Context, Result};
use std::{
    collections::BTreeMap,
    sync::{mpsc, Arc},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::TcpStream,
    sync::mpsc as channel,
    task::JoinSet,
    time::{interval, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Path {
    Yggdrasil,
    Direct(u8),
}
enum Event {
    Packet(Path, Message),
    Failed(Path),
    Prepared(u8, Result<Prepared>),
    Established(u8, Result<Link>),
}
struct Active {
    link_endpoint: quinn::Endpoint,
    connection: quinn::Connection,
    outgoing: channel::Sender<Message>,
    tag: [u8; 32],
}
impl Drop for Active {
    fn drop(&mut self) {
        self.connection.close(0u32.into(), b"path closed");
        self.link_endpoint.close(0u32.into(), b"path closed");
    }
}

fn spawn_path<R, W>(
    tasks: &mut JoinSet<()>,
    path: Path,
    mut read: R,
    mut write: W,
    receive_key: [u8; 32],
    send_key: [u8; 32],
    events: channel::Sender<Event>,
) -> channel::Sender<Message>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let (tx, mut rx) = channel::channel(128);
    tasks.spawn(async move {
        let receive = async {
            loop {
                let message = wire::read(&mut read, &receive_key)
                    .await?
                    .context("Peer disconnected")?;
                events
                    .send(Event::Packet(path, message))
                    .await
                    .map_err(|_| anyhow::anyhow!("Session ended"))?;
            }
            #[allow(unreachable_code)]
            Ok::<(), anyhow::Error>(())
        };
        let send = async {
            while let Some(message) = rx.recv().await {
                wire::write(&mut write, &send_key, &message).await?;
            }
            Ok::<(), anyhow::Error>(())
        };
        tokio::select! { _ = receive => {}, _ = send => {} }
        let _ = events.send(Event::Failed(path)).await;
    });
    tx
}

fn prepare(
    tasks: &mut JoinSet<()>,
    events: &channel::Sender<Event>,
    server: &str,
    attempt: u8,
    key: [u8; 32],
    me: &Arc<Identity>,
    peer: [u8; 32],
) {
    let (events, server, me) = (events.clone(), server.to_owned(), me.clone());
    tasks.spawn(async move {
        let result = quic::prepare(&server, attempt, &key, &me, &peer).await;
        let _ = events.send(Event::Prepared(attempt, result)).await;
    });
}

pub(crate) async fn run(
    stream: TcpStream,
    key: [u8; 32],
    me: Arc<Identity>,
    peer: [u8; 32],
    initiator: bool,
    messages: channel::Receiver<String>,
    ui: &mpsc::Sender<ChatEvent>,
) -> Result<()> {
    run_with_stun(
        stream,
        key,
        me,
        peer,
        initiator,
        messages,
        ui,
        "stun.l.google.com:19302",
    )
    .await
}

#[cfg(test)]
#[path = "tests/hybrid_tests.rs"]
mod tests;

#[allow(clippy::too_many_arguments)]
async fn run_with_stun(
    stream: TcpStream,
    key: [u8; 32],
    me: Arc<Identity>,
    peer: [u8; 32],
    initiator: bool,
    mut messages: channel::Receiver<String>,
    ui: &mpsc::Sender<ChatEvent>,
    stun: &str,
) -> Result<()> {
    let _ = ui.send(ChatEvent::Connected(stream.peer_addr()?.to_string()));
    let _ = ui.send(ChatEvent::TransportChanged("Yggdrasil".into()));
    let mut tasks = JoinSet::new();
    let (event_tx, mut events) = channel::channel(128);
    let (read, write) = stream.into_split();
    let ygg = spawn_path(
        &mut tasks,
        Path::Yggdrasil,
        read,
        write,
        key,
        key,
        event_tx.clone(),
    );
    let mut ygg_alive = true;
    let mut last_ygg = Instant::now();
    let mut direct: Option<Active> = None;
    let mut preferred = false;
    let mut prepared = None;
    let mut peer_offer = None;
    let mut peer_ready = None;
    let mut activate = None;
    let mut establishing = false;
    let mut attempt_failed = false;
    let mut attempt = 0;
    let mut retry_at = None;
    let mut next_id = 1u64;
    let mut receive_next = 1u64;
    let mut pending = BTreeMap::<u64, (String, Instant)>::new();
    let mut reordered = BTreeMap::new();
    let mut tick = interval(Duration::from_secs(2));
    prepare(&mut tasks, &event_tx, stun, attempt, key, &me, peer);
    loop {
        let mut fallback = false;
        let mut notify_fallback = true;
        tokio::select! {
            text = messages.recv(), if pending.len() < 64 => {
                let Some(text) = text else { return Ok(()); };
                let message = Message::Data { id: next_id, text: text.clone() };
                message.encode()?;
                pending.insert(next_id, (text.clone(), Instant::now()));
                next_id = next_id.checked_add(1).context("Message IDs exhausted")?;
                if preferred {
                    if direct.as_ref().context("Missing direct path")?.outgoing.try_send(message).is_err() {
                        fallback = true;
                    }
                } else {
                    ygg.try_send(message).context("Yggdrasil send queue unavailable")?;
                }
                let _ = ui.send(ChatEvent::Sent(text));
            }
            event = events.recv() => {
                match event.context("Session event channel closed")? {
                    Event::Packet(path, message) => {
                        if let Path::Direct(generation) = path {
                            if generation != attempt || direct.is_none() { continue; }
                        } else { last_ygg = Instant::now(); }
                        match message {
                            Message::Data { id, text } => {
                                if id >= receive_next {
                                    if id - receive_next >= 64 { bail!("Peer exceeded receive window"); }
                                    reordered.entry(id).or_insert(text);
                                    while let Some(text) = reordered.remove(&receive_next) {
                                        let _ = ui.send(ChatEvent::Received(text));
                                        receive_next += 1;
                                    }
                                }
                                let ack = Message::Ack(id);
                                if ygg_alive { ygg.try_send(ack).context("Yggdrasil ACK queue full")?; }
                                else if let Some(link) = &direct { let _ = link.outgoing.try_send(ack); }
                            }
                            Message::Ack(id) => { pending.remove(&id); }
                            Message::Ping if path == Path::Yggdrasil => { let _ = ygg.try_send(Message::Pong); }
                            Message::Pong if path == Path::Yggdrasil => {}
                            Message::DirectOffer(offer) if path == Path::Yggdrasil => {
                                if offer.attempt < attempt { continue; }
                                if offer.attempt != attempt { bail!("Unexpected direct attempt"); }
                                quic::verify_offer(&offer, &key, &me.identity_public(), &peer)?;
                                if peer_offer.is_some() { bail!("Duplicate direct offer"); }
                                peer_offer = Some(offer);
                            }
                            Message::Ready(tag) if path == Path::Yggdrasil => {
                                if !attempt_failed { peer_ready = Some(tag); }
                            }
                            Message::Activate(tag) if path == Path::Yggdrasil && !initiator => {
                                if !attempt_failed { activate = Some(tag); }
                            }
                            Message::Fallback(generation) if path == Path::Yggdrasil => {
                                if generation == attempt { fallback = true; notify_fallback = false; }
                            }
                            Message::Retry(next) if path == Path::Yggdrasil && !initiator => {
                                if next != attempt + 1 { bail!("Unexpected retry generation"); }
                                direct = None; preferred = false;
                                attempt = next; prepared = None; peer_offer = None;
                                peer_ready = None; activate = None; establishing = false;
                                attempt_failed = false;
                                prepare(&mut tasks, &event_tx, stun, attempt, key, &me, peer);
                            }
                            _ => {
                                if path == Path::Yggdrasil { bail!("Unexpected control message"); }
                                fallback = true;
                            }
                        }
                    }
                    Event::Prepared(generation, result) if generation == attempt && !attempt_failed => match result {
                        Ok(local) => {
                            ygg.try_send(Message::DirectOffer(local.offer.clone())).context("Offer queue full")?;
                            prepared = Some(local);
                        }
                        Err(_) => fallback = true,
                    },
                    Event::Established(generation, result) if generation == attempt && !attempt_failed => match result {
                        Ok(link) => {
                            let outgoing = spawn_path(&mut tasks, Path::Direct(attempt), link.recv, link.send,
                                link.receive_key, link.send_key, event_tx.clone());
                            ygg.try_send(Message::Ready(link.tag)).context("Ready queue full")?;
                            direct = Some(Active { link_endpoint: link.endpoint, connection: link.connection, outgoing, tag: link.tag });
                        }
                        Err(_) => fallback = true,
                    },
                    Event::Failed(Path::Yggdrasil) => {
                        ygg_alive = false;
                        if direct.is_none() || !preferred { bail!("Yggdrasil disconnected"); }
                        let _ = ui.send(ChatEvent::TransportChanged("Direct IPv4 (fallback unavailable)".into()));
                    }
                    Event::Failed(Path::Direct(generation)) if generation == attempt => fallback = true,
                    _ => {}
                }
            }
            _ = tick.tick() => {
                if ygg_alive {
                    if last_ygg.elapsed() > Duration::from_secs(10) {
                        ygg_alive = false;
                        if !preferred { bail!("Yggdrasil heartbeat timed out"); }
                    } else { let _ = ygg.try_send(Message::Ping); }
                }
                if preferred && pending.values().any(|(_, sent)| sent.elapsed() > Duration::from_secs(6)) {
                    fallback = true;
                }
            }
            _ = async { match retry_at { Some(at) => tokio::time::sleep_until(at).await, None => std::future::pending().await } } => {
                retry_at = None;
                attempt += 1; prepared = None; peer_offer = None;
                peer_ready = None; activate = None; establishing = false;
                attempt_failed = false;
                ygg.try_send(Message::Retry(attempt)).context("Retry queue full")?;
                let _ = ui.send(ChatEvent::TransportChanged(format!("Yggdrasil; retrying IPv4 {attempt}/3")));
                prepare(&mut tasks, &event_tx, stun, attempt, key, &me, peer);
            }
            _ = tasks.join_next(), if !tasks.is_empty() => {}
        }
        if fallback && !attempt_failed {
            attempt_failed = true;
            prepared = None;
            if !ygg_alive {
                bail!("Both connection paths are unavailable");
            }
            direct = None;
            preferred = false;
            if notify_fallback {
                ygg.try_send(Message::Fallback(attempt))
                    .context("Fallback queue full")?;
            }
            for (&id, (text, sent)) in &mut pending {
                *sent = Instant::now();
                ygg.try_send(Message::Data {
                    id,
                    text: text.clone(),
                })
                .context("Fallback queue full")?;
            }
            let _ = ui.send(ChatEvent::TransportChanged("Yggdrasil".into()));
            if initiator && attempt < 3 && retry_at.is_none() {
                retry_at = Some(Instant::now() + Duration::from_secs(1 << attempt));
            }
        }
        if !attempt_failed
            && !establishing
            && direct.is_none()
            && prepared.is_some()
            && peer_offer.is_some()
            && retry_at.is_none()
        {
            establishing = true;
            let (local, remote, sender) = (
                prepared.take().unwrap(),
                peer_offer.clone().unwrap(),
                event_tx.clone(),
            );
            let generation = attempt;
            tasks.spawn(async move {
                let result = quic::establish(local, remote, key, initiator).await;
                let _ = sender.send(Event::Established(generation, result)).await;
            });
        }
        if let Some(link) = &direct {
            if !preferred && peer_ready == Some(link.tag) {
                if initiator {
                    ygg.try_send(Message::Activate(link.tag))
                        .context("Switch queue full")?;
                }
                if initiator || activate == Some(link.tag) {
                    preferred = true;
                    retry_at = None;
                    for (&id, (text, sent)) in &mut pending {
                        *sent = Instant::now();
                        link.outgoing
                            .try_send(Message::Data {
                                id,
                                text: text.clone(),
                            })
                            .context("Direct queue full")?;
                    }
                    let _ = ui.send(ChatEvent::TransportChanged("Direct IPv4".into()));
                }
            }
        }
    }
}
