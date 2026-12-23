//! Terminals over Mosh (the mobile shell): they run over UDP beside the SSH
//! connection, so they go on when the network drops, changes or the computer
//! sleeps. SSH only starts `mosh-server` and brings back its port and key.
//!
//! This is Orbital's own client, written from the protocol (version 2) because
//! the existing ones are GPL. Every packet is sealed with AES-128-OCB. Each side
//! keeps numbered states and sends the difference from one the other side has
//! confirmed: here that state is what was typed, there it is the screen. A lost
//! packet therefore never has to be sent again as it was.
//!
//! [`Link`] is the protocol without a network, so tests can lose packets at will;
//! [`run`] moves its packets over UDP.

use crate::error::{Error, Result};
use crate::shell::quote;
use crate::terminal::TermEvent;
use base64::Engine as _;
use ocb3::aead::{Aead, KeyInit};
use std::collections::{BTreeMap, VecDeque};
use std::io::{Read, Write};
use std::net::SocketAddr;
use std::num::NonZeroU16;
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use vt100::{Parser, Screen};
use zeroize::Zeroizing;

type Cipher = ocb3::Ocb3<aes::Aes128, ocb3::consts::U12>;

/// Set in the packets a server sends.
const FROM_SERVER: u64 = 1 << 63;
/// The state that means "I'm done".
const OVER: u64 = u64::MAX;
/// Bytes of an instruction in one packet: small enough for any network.
const FRAGMENT: usize = 1100;
/// Typed bytes under way at once, at most; a long paste goes out bit by bit. It is all sent
/// again when any packet of it is lost, so it halves on a loss and grows back. No more than
/// 2 KB: `mosh-server` hangs for good when it hands the shell more than fits in the
/// terminal's buffer while the shell is still writing.
const WINDOW: usize = 2 * 1024;
const CHUNK: usize = 1024;
/// How long a new screen waits for something else to confirm it with.
const ACK_DELAY: Duration = Duration::from_millis(60);
/// Something is said at least this often, so both sides know the other is there.
const HEARTBEAT: Duration = Duration::from_secs(3);
/// Nothing heard for this long: the user is told.
const QUIET: Duration = Duration::from_secs(7);
/// Nothing heard for this long: try from a new port (the old way may be gone).
const HOP: Duration = Duration::from_secs(10);
/// The most screens kept, and the largest instruction accepted.
const MAX_STATES: usize = 64;
const MAX_INSTRUCTION: u64 = 16 * 1024 * 1024;

// ---------- the parts of a packet ----------

/// Just enough of protobuf: fields of whole numbers and bytes.
mod wire {
    pub enum Value<'a> {
        Number(u64),
        Bytes(&'a [u8]),
    }

    pub fn put_varint(out: &mut Vec<u8>, mut n: u64) {
        while n >= 0x80 {
            out.push(n as u8 | 0x80);
            n >>= 7;
        }
        out.push(n as u8);
    }

    pub fn number(out: &mut Vec<u8>, field: u64, n: u64) {
        put_varint(out, field << 3);
        put_varint(out, n);
    }

    pub fn bytes(out: &mut Vec<u8>, field: u64, b: &[u8]) {
        put_varint(out, field << 3 | 2);
        put_varint(out, b.len() as u64);
        out.extend_from_slice(b);
    }

    fn varint(d: &mut &[u8]) -> Option<u64> {
        let mut n = 0u64;
        for shift in (0..70).step_by(7) {
            let (&b, rest) = d.split_first()?;
            *d = rest;
            n |= u64::from(b & 0x7f).checked_shl(shift).unwrap_or(0);
            if b & 0x80 == 0 {
                return Some(n);
            }
        }
        None
    }

    /// Every field in order; None when it is damaged.
    pub fn fields(mut d: &[u8]) -> Option<Vec<(u64, Value<'_>)>> {
        let mut out = Vec::new();
        while !d.is_empty() {
            let tag = varint(&mut d)?;
            let value = match tag & 7 {
                0 => Value::Number(varint(&mut d)?),
                kind => {
                    let len = match kind {
                        1 => 8,
                        2 => usize::try_from(varint(&mut d)?).ok()?,
                        5 => 4,
                        _ => return None,
                    };
                    let b = d.get(..len)?;
                    d = &d[len..];
                    Value::Bytes(b)
                }
            };
            out.push((tag >> 3, value));
        }
        Some(out)
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Instruction {
    old: u64,
    new: u64,
    ack: u64,
    throwaway: u64,
    diff: Vec<u8>,
}

impl Instruction {
    fn encode(&self) -> Vec<u8> {
        let mut m = Vec::new();
        wire::number(&mut m, 1, 2); // protocol version
        wire::number(&mut m, 2, self.old);
        wire::number(&mut m, 3, self.new);
        wire::number(&mut m, 4, self.ack);
        wire::number(&mut m, 5, self.throwaway);
        wire::bytes(&mut m, 6, &self.diff);
        // Random filler, so a packet's length doesn't tell which key was pressed.
        let filler = uuid::Uuid::new_v4().into_bytes();
        wire::bytes(&mut m, 7, &filler[..usize::from(filler[0] % 16)]);
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        // Writing to memory can't fail.
        let _ = z.write_all(&m);
        z.finish().unwrap_or_default()
    }

    fn decode(packed: &[u8]) -> Option<Self> {
        let mut m = Vec::new();
        flate2::read::ZlibDecoder::new(packed)
            .take(MAX_INSTRUCTION)
            .read_to_end(&mut m)
            .ok()?;
        let mut i = Self::default();
        for (field, v) in wire::fields(&m)? {
            match (field, v) {
                (1, wire::Value::Number(version)) if version != 2 => return None,
                (2, wire::Value::Number(n)) => i.old = n,
                (3, wire::Value::Number(n)) => i.new = n,
                (4, wire::Value::Number(n)) => i.ack = n,
                (5, wire::Value::Number(n)) => i.throwaway = n,
                (6, wire::Value::Bytes(b)) => i.diff = b.to_vec(),
                _ => {}
            }
        }
        Some(i)
    }
}

/// What the user did.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Input {
    Keys(Vec<u8>),
    Size(u16, u16),
}

/// The difference between two states of the user's side: the inputs in between.
fn encode_inputs<'a>(inputs: impl Iterator<Item = &'a Input>) -> Vec<u8> {
    let mut out = Vec::new();
    for i in inputs {
        let mut inner = Vec::new();
        let field = match i {
            Input::Keys(k) => {
                wire::bytes(&mut inner, 4, k);
                2
            }
            Input::Size(cols, rows) => {
                wire::number(&mut inner, 5, u64::from(*cols));
                wire::number(&mut inner, 6, u64::from(*rows));
                3
            }
        };
        let mut one = Vec::new();
        wire::bytes(&mut one, field, &inner);
        wire::bytes(&mut out, 1, &one);
    }
    out
}

/// What the server did to the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Change {
    Text(Vec<u8>),
    Size(NonZeroU16, NonZeroU16),
}

fn decode_changes(diff: &[u8]) -> Option<Vec<Change>> {
    let mut out = Vec::new();
    for (_, v) in wire::fields(diff)? {
        let wire::Value::Bytes(one) = v else { continue };
        for (kind, v) in wire::fields(one)? {
            let wire::Value::Bytes(inner) = v else { continue };
            let inner = wire::fields(inner)?;
            match kind {
                2 => out.extend(inner.into_iter().filter_map(|(f, v)| match v {
                    wire::Value::Bytes(b) if f == 4 => Some(Change::Text(b.to_vec())),
                    _ => None,
                })),
                3 => {
                    let get = |field| {
                        inner.iter().find_map(|(f, v)| match v {
                            wire::Value::Number(n) if *f == field => u16::try_from(*n).ok().and_then(NonZeroU16::new),
                            _ => None,
                        })
                    };
                    out.push(Change::Size(get(5)?, get(6)?));
                }
                // 7 tells which keys are on the screen, for clients that guess.
                _ => {}
            }
        }
    }
    Some(out)
}

/// Puts an instruction's pieces back together, in whatever order they come.
#[derive(Default)]
struct Assembly {
    id: u64,
    pieces: BTreeMap<u16, Vec<u8>>,
    total: Option<u16>,
}

impl Assembly {
    fn add(&mut self, payload: &[u8]) -> Option<Vec<u8>> {
        let id = u64::from_be_bytes(payload.get(..8)?.try_into().ok()?);
        let n = u16::from_be_bytes(payload.get(8..10)?.try_into().ok()?);
        if id != self.id || (self.pieces.is_empty() && self.total.is_none()) {
            *self = Self { id, ..Self::default() };
        }
        let (last, n) = (n & 0x8000 != 0, n & 0x7fff);
        if last {
            self.total = Some(n + 1);
        }
        self.pieces.insert(n, payload[10..].to_vec());
        if self.total.map(usize::from) != Some(self.pieces.len()) {
            return None;
        }
        self.total = None;
        Some(std::mem::take(&mut self.pieces).into_values().flatten().collect())
    }
}

// ---------- the connection ----------

/// What the user should see after a packet.
#[derive(Debug, Default, PartialEq, Eq)]
struct Seen {
    output: Vec<u8>,
    /// The server is done: the shell has ended.
    over: bool,
}

struct Link {
    cipher: Cipher,
    started: Instant,
    seq: u64,
    instruction: u64,
    // The user's side: inputs numbered from 1, the ones the server hasn't confirmed yet.
    waiting: VecDeque<(u64, Input)>,
    typed: u64,
    confirmed: u64,
    /// The last input that went out at least once.
    sent: u64,
    room: usize,
    // The screen: states the server may still refer to.
    screens: BTreeMap<u64, Screen>,
    shown: (u64, Screen),
    latest: u64,
    assembly: Assembly,
    // Timing.
    their_time: Option<(u16, Instant)>,
    newest: u64,
    trip: Option<Duration>,
    heard: Option<Instant>,
    last_sent: Option<Instant>,
    ack_at: Option<Instant>,
    closing: bool,
    /// [`QUIET`] and [`HOP`]; shorter in tests.
    quiet_after: Duration,
    hop_after: Duration,
}

fn screen(cols: u16, rows: u16) -> Screen {
    let one = NonZeroU16::MIN;
    Parser::new(NonZeroU16::new(rows).unwrap_or(one), NonZeroU16::new(cols).unwrap_or(one), 0)
        .screen()
        .clone()
}

impl Link {
    fn new(key: &[u8; 16], cols: u32, rows: u32, now: Instant) -> Self {
        let blank = screen(80, 24);
        let mut l = Self {
            cipher: Cipher::new(key.into()),
            started: now,
            seq: 0,
            instruction: 0,
            waiting: VecDeque::new(),
            typed: 0,
            confirmed: 0,
            sent: 0,
            room: WINDOW,
            screens: BTreeMap::from([(0, blank.clone())]),
            shown: (0, blank),
            latest: 0,
            assembly: Assembly::default(),
            their_time: None,
            newest: 0,
            trip: None,
            heard: None,
            last_sent: None,
            ack_at: None,
            closing: false,
            quiet_after: QUIET,
            hop_after: HOP,
        };
        l.resize(cols, rows);
        l
    }

    fn input(&mut self, i: Input) {
        self.typed += 1;
        self.waiting.push_back((self.typed, i));
    }

    fn keys(&mut self, data: &[u8]) {
        for chunk in data.chunks(CHUNK) {
            self.input(Input::Keys(chunk.to_vec()));
        }
    }

    fn resize(&mut self, cols: u32, rows: u32) {
        let fit = |n: u32| n.clamp(1, 1000) as u16;
        self.input(Input::Size(fit(cols), fit(rows)));
    }

    /// Ask the server to end the session.
    fn close(&mut self) {
        self.closing = true;
        self.last_sent = None;
    }

    fn millis(&self, now: Instant) -> u16 {
        (now.duration_since(self.started).as_millis() % 65536) as u16
    }

    /// How long to wait for a confirmation before saying it again.
    fn patience(&self) -> Duration {
        self.trip
            .map_or(Duration::from_millis(500), |t| t * 3 / 2 + Duration::from_millis(150))
            .clamp(Duration::from_millis(200), Duration::from_secs(1))
    }

    /// When [`Link::packets`] will next have something to say.
    fn wake(&self, now: Instant) -> Instant {
        let Some(last) = self.last_sent else { return now };
        if self.unsent() {
            return now;
        }
        let mut at = last + HEARTBEAT;
        if !self.waiting.is_empty() || self.closing {
            at = at.min(last + self.patience());
        }
        self.ack_at.map_or(at, |a| at.min(a))
    }

    /// Inputs that fit in the window and haven't gone out yet.
    fn unsent(&self) -> bool {
        self.window().0 > self.sent
    }

    /// The last input to send now, and how many there are.
    fn window(&self) -> (u64, usize) {
        let mut size = 0;
        let mut last = (self.confirmed, 0);
        for (n, i) in &self.waiting {
            size += match i {
                Input::Keys(k) => k.len(),
                Input::Size(..) => 8,
            };
            if size > self.room && last.1 > 0 {
                break;
            }
            last = (*n, last.1 + 1);
        }
        last
    }

    /// The packets to send now, if it is time for any.
    fn packets(&mut self, now: Instant) -> Vec<Vec<u8>> {
        if self.wake(now) > now {
            return Vec::new();
        }
        let overdue = self.last_sent.is_some_and(|at| now >= at + self.patience());
        if overdue && !self.waiting.is_empty() && !self.unsent() {
            self.room = (self.room / 2).max(CHUNK);
        }
        let (last, count) = self.window();
        let i = Instruction {
            old: self.confirmed,
            new: if self.closing { OVER } else { last },
            ack: self.latest,
            throwaway: self.confirmed,
            diff: encode_inputs(self.waiting.iter().take(count).map(|(_, i)| i)),
        };
        self.sent = self.sent.max(last);
        self.last_sent = Some(now);
        self.ack_at = None;
        self.instruction += 1;
        let packed = i.encode();
        let n = packed.chunks(FRAGMENT).len();
        (0u16..)
            .zip(packed.chunks(FRAGMENT))
            .map(|(k, piece)| {
                let mut p = Vec::with_capacity(piece.len() + 14);
                p.extend_from_slice(&self.millis(now).to_be_bytes());
                // Their clock back to them, plus how long it lay here: that is how both measure the trip.
                let reply = match self.their_time.take() {
                    Some((t, at)) if now.duration_since(at) < Duration::from_secs(1) => {
                        t.wrapping_add(now.duration_since(at).as_millis() as u16)
                    }
                    _ => u16::MAX,
                };
                p.extend_from_slice(&reply.to_be_bytes());
                p.extend_from_slice(&self.instruction.to_be_bytes());
                let last = usize::from(k) + 1 == n;
                p.extend_from_slice(&(k | if last { 0x8000 } else { 0 }).to_be_bytes());
                p.extend_from_slice(piece);
                self.seq += 1;
                seal(&self.cipher, self.seq, &p)
            })
            .collect()
    }

    /// A packet came in. None when it isn't from this session's server.
    fn receive(&mut self, packet: &[u8], now: Instant) -> Option<Seen> {
        let (seq, plain) = open(&self.cipher, packet)?;
        if seq & FROM_SERVER == 0 || plain.len() < 4 {
            return None;
        }
        // A late packet says nothing new about time.
        if seq > self.newest {
            self.newest = seq;
            let time = u16::from_be_bytes([plain[0], plain[1]]);
            let reply = u16::from_be_bytes([plain[2], plain[3]]);
            self.their_time = (time != u16::MAX).then_some((time, now));
            if reply != u16::MAX {
                let trip = Duration::from_millis(self.millis(now).wrapping_sub(reply).into());
                if trip < Duration::from_secs(5) {
                    self.trip = Some(self.trip.map_or(trip, |t| (t * 7 + trip) / 8));
                }
            }
        }
        self.heard = Some(now);
        let mut seen = Seen::default();
        if let Some(i) = self.assembly.add(&plain[4..]).and_then(|p| Instruction::decode(&p)) {
            self.apply(i, now, &mut seen);
        }
        Some(seen)
    }

    fn apply(&mut self, i: Instruction, now: Instant, seen: &mut Seen) {
        if i.ack == OVER {
            seen.over = self.closing;
        } else if i.ack > self.confirmed && i.ack <= self.typed {
            self.confirmed = i.ack;
            self.waiting.retain(|(n, _)| *n > i.ack);
            self.room = (self.room * 2).min(WINDOW);
        }
        if self.screens.contains_key(&i.new) {
            // Known already, so the confirmation of it got lost.
            self.ack_at.get_or_insert(now + ACK_DELAY);
            return;
        }
        let Some(old) = self.screens.get(&i.old) else { return };
        let Some(changes) = decode_changes(&i.diff) else { return };
        let (rows, cols) = old.size();
        let mut p = Parser::new(rows, cols, 0);
        *p.screen_mut() = old.clone();
        let mut raw = Vec::new();
        for c in changes {
            match c {
                Change::Text(t) => {
                    p.process(&t);
                    raw.extend(t);
                }
                Change::Size(cols, rows) => p.set_size(rows, cols),
            }
        }
        let next = p.screen().clone();
        self.screens.retain(|n, _| *n >= i.throwaway);
        while self.screens.len() >= MAX_STATES {
            self.screens.pop_first();
        }
        self.screens.insert(i.new, next.clone());
        self.ack_at.get_or_insert(now + ACK_DELAY);
        if i.new == OVER {
            seen.over = true;
            self.ack_at = Some(now);
        }
        if i.new <= self.latest {
            return;
        }
        self.latest = i.new;
        seen.output = if self.shown.0 == i.old {
            // What the server wrote fits what is on screen: pass it on as it is, with
            // everything this emulator doesn't know (titles, the clipboard).
            raw
        } else if self.shown.1.size() == next.size() {
            next.state_diff(&self.shown.1).into()
        } else {
            next.state_formatted().into()
        };
        self.shown = (i.new, next);
    }
}

fn nonce(seq: u64) -> [u8; 12] {
    let mut n = [0; 12];
    n[4..].copy_from_slice(&seq.to_be_bytes());
    n
}

fn seal(cipher: &Cipher, seq: u64, plain: &[u8]) -> Vec<u8> {
    let mut out = seq.to_be_bytes().to_vec();
    // Only a message of many gigabytes can fail.
    out.extend(cipher.encrypt(&nonce(seq).into(), plain).unwrap_or_default());
    out
}

fn open(cipher: &Cipher, packet: &[u8]) -> Option<(u64, Vec<u8>)> {
    let seq = u64::from_be_bytes(packet.get(..8)?.try_into().ok()?);
    let plain = cipher.decrypt(&nonce(seq).into(), &packet[8..]).ok()?;
    Some((seq, plain))
}

// ---------- starting it ----------

pub(crate) const NOT_INSTALLED: &str = "ORBITAL-NO-MOSH";

/// Starts `mosh-server`, which prints its port and key and goes to the background.
/// One nobody comes back to ends after a week.
pub(crate) fn start_script(cwd: Option<&str>) -> String {
    let shell = crate::terminal::shell_command(cwd, None)
        .map(|c| format!(" -- sh -c {}", quote(&c)))
        .unwrap_or_default();
    format!(
        "PATH=\"$PATH:/usr/local/bin:/opt/homebrew/bin:/snap/bin\"; command -v mosh-server >/dev/null 2>&1 || {{ echo {NOT_INSTALLED}; exit 0; }}; \
         export MOSH_SERVER_NETWORK_TMOUT=604800; \
         go() {{ mosh-server new -s -c 256 -l LANG=\"$1\" -l LC_ALL=\"$1\"{shell} 2>&1; }}; \
         out=$(go C.UTF-8) || out=$(go en_US.UTF-8); printf '%s\\n' \"$out\""
    )
}

pub struct Ticket {
    pub port: u16,
    pub key: Zeroizing<[u8; 16]>,
}

/// The port and key in what `mosh-server new` printed.
pub fn parse_ticket(out: &str) -> Option<Ticket> {
    let mut w = out.lines().find_map(|l| l.trim().strip_prefix("MOSH CONNECT "))?.split_whitespace();
    let port = w.next()?.parse().ok()?;
    let key = base64::engine::general_purpose::STANDARD_NO_PAD.decode(w.next()?).ok()?;
    Some(Ticket {
        port,
        key: Zeroizing::new(key.try_into().ok()?),
    })
}

/// What `mosh-server` said when it didn't start, without anything secret.
pub(crate) fn complaint(out: &str) -> String {
    out.lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.contains("MOSH CONNECT"))
        .unwrap_or("it printed nothing")
        .chars()
        .take(200)
        .collect()
}

pub(crate) enum Ask {
    Keys(Vec<u8>),
    Size(u32, u32),
    Close,
}

/// How long the first answer may take before the way counts as blocked.
const FIRST_ANSWER: Duration = Duration::from_secs(8);

async fn socket(to: SocketAddr) -> std::io::Result<UdpSocket> {
    UdpSocket::bind(if to.is_ipv6() { "[::]:0" } else { "0.0.0.0:0" }).await
}

/// Joins the session and runs it until the shell ends or the terminal is closed.
/// Returns once the server has answered.
pub(crate) async fn open_session<F>(
    server: SocketAddr,
    ticket: &Ticket,
    cols: u32,
    rows: u32,
    sink: F,
) -> Result<(mpsc::UnboundedSender<Ask>, tokio::task::JoinHandle<()>)>
where
    F: Fn(TermEvent) + Send + Sync + 'static,
{
    let udp = socket(server).await?;
    let link = Link::new(&ticket.key, cols, rows, Instant::now());
    let (ask, asked) = mpsc::unbounded_channel();
    let (ready, answered) = tokio::sync::oneshot::channel();
    let task = tokio::spawn(run(udp, server, link, asked, ready, sink));
    match tokio::time::timeout(FIRST_ANSWER, answered).await {
        Ok(Ok(())) => Ok((ask, task)),
        _ => {
            task.abort();
            Err(Error::InvalidInput(format!(
                "Mosh started on the server, but nothing came back on UDP port {}. Allow UDP ports 60000 to 61000 in the server's firewall and in your provider's (security group or security list).",
                ticket.port
            )))
        }
    }
}

async fn run<F>(
    mut udp: UdpSocket,
    server: SocketAddr,
    mut link: Link,
    mut asked: mpsc::UnboundedReceiver<Ask>,
    ready: tokio::sync::oneshot::Sender<()>,
    sink: F,
) where
    F: Fn(TermEvent) + Send + Sync + 'static,
{
    let mut ready = Some(ready);
    let mut buf = vec![0; 65536];
    let mut quiet = false;
    let mut hopped = Instant::now();
    let mut closing: Option<Instant> = None;
    loop {
        let now = Instant::now();
        for p in link.packets(now) {
            // Without a network this fails; the next try may not.
            let _ = udp.send_to(&p, server).await;
        }
        if closing.is_some_and(|at| now > at) {
            break;
        }
        let silent = now.duration_since(link.heard.unwrap_or(link.started));
        if ready.is_none() && quiet != (silent > link.quiet_after) {
            quiet = !quiet;
            sink(TermEvent::Quiet(quiet));
        }
        if silent > link.hop_after && now.duration_since(hopped) > link.hop_after {
            hopped = now;
            if let Ok(s) = socket(server).await {
                udp = s;
            }
        }
        // Looks up often enough for the silence above, and after the computer slept.
        let wake = link.wake(now).min(now + link.quiet_after.min(Duration::from_secs(1)));
        tokio::select! {
            got = udp.recv_from(&mut buf) => {
                let Ok((n, _)) = got else {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                };
                let Some(seen) = link.receive(&buf[..n], Instant::now()) else { continue };
                if let Some(r) = ready.take() {
                    let _ = r.send(());
                }
                if !seen.output.is_empty() {
                    sink(TermEvent::Data(seen.output));
                }
                if seen.over {
                    // Tell the server a few times that this was heard; it stops waiting then.
                    for _ in 0..3 {
                        link.last_sent = None;
                        for p in link.packets(Instant::now()) {
                            let _ = udp.send_to(&p, server).await;
                        }
                    }
                    break;
                }
            }
            a = asked.recv(), if closing.is_none() => match a {
                Some(Ask::Keys(k)) => link.keys(&k),
                Some(Ask::Size(c, r)) => link.resize(c, r),
                Some(Ask::Close) | None => {
                    link.close();
                    closing = Some(Instant::now() + Duration::from_secs(3));
                }
            },
            _ = tokio::time::sleep_until(wake.into()) => {}
        }
    }
    sink(TermEvent::Exit(Some(0)));
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: [u8; 16] = [7; 16];

    #[test]
    fn the_ticket_is_read_and_never_repeated() {
        let out = "\r\nMOSH CONNECT 60001 4NeCCgvZFe2RnPgrcU1PQw\r\n\nmosh-server (mosh 1.4.0)\n";
        let t = parse_ticket(out).unwrap();
        assert_eq!((t.port, t.key[0]), (60001, 0xe0));
        assert_eq!(complaint(out), "mosh-server (mosh 1.4.0)");
        for bad in [
            "",
            "MOSH CONNECT",
            "MOSH CONNECT 99999 4NeCCgvZFe2RnPgrcU1PQw",
            "MOSH CONNECT 60001 short",
            "MOSH CONNECT 60001 !!!",
        ] {
            assert!(parse_ticket(bad).is_none(), "{bad}");
        }
        assert!(start_script(Some("/srv/a b")).contains("/srv/a b"));
    }

    /// RFC 7253, appendix A: the cipher and the nonce are what Mosh uses.
    #[test]
    fn sealed_as_the_standard_says() {
        let key: [u8; 16] = std::array::from_fn(|i| i as u8);
        let cipher = Cipher::new(&key.into());
        let nonce: [u8; 12] = [0xBB, 0xAA, 0x99, 0x88, 0x77, 0x66, 0x55, 0x44, 0x33, 0x22, 0x11, 0x00];
        let tag = cipher.encrypt(&nonce.into(), &b""[..]).unwrap();
        assert_eq!(hex(&tag), "785407bfffc8ad9edcc5520ac9111ee6");
        let p = seal(&cipher, 5, b"hello");
        assert_eq!(open(&cipher, &p), Some((5, b"hello".to_vec())));
        let mut bad = p.clone();
        bad[10] ^= 1;
        assert_eq!(open(&cipher, &bad), None);
        assert_eq!(open(&cipher, &p[..7]), None);
    }

    fn hex(b: &[u8]) -> String {
        b.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn damaged_messages_are_refused() {
        for bad in [&[0x0a, 0xff][..], &[0x0a, 5, 1], &[0xff; 12], &[0x0b]] {
            assert!(wire::fields(bad).is_none(), "{bad:?}");
        }
        assert!(Instruction::decode(b"not zlib").is_none());
        let i = Instruction {
            old: 3,
            new: OVER,
            ack: 300,
            throwaway: 2,
            diff: b"x".to_vec(),
        };
        assert_eq!(Instruction::decode(&i.encode()), Some(i));
        let mut a = Assembly::default();
        assert_eq!(a.add(&[1; 5]), None);
        let piece = |id: u64, n: u16, b: &[u8]| [&id.to_be_bytes()[..], &n.to_be_bytes(), b].concat();
        assert_eq!(a.add(&piece(1, 0x8001, b"lo")), None);
        assert_eq!(a.add(&piece(1, 0, b"hel")), Some(b"hello".to_vec()));
        assert_eq!(a.add(&piece(2, 1, b"old")), None);
        assert_eq!(a.add(&piece(3, 0x8000, b"new")), Some(b"new".to_vec()));
    }

    /// The other end, as simple as the protocol allows: it echoes keys on its screen.
    struct Server {
        cipher: Cipher,
        seq: u64,
        got: u64,
        keys: Vec<u8>,
        size: Option<(u64, u64)>,
        states: Vec<Vec<u8>>,
        known: usize,
        assembly: Assembly,
        over: bool,
    }

    impl Server {
        fn new() -> Self {
            Self {
                cipher: Cipher::new(&KEY.into()),
                seq: 0,
                got: 0,
                keys: vec![],
                size: None,
                states: vec![vec![]],
                known: 0,
                assembly: Assembly::default(),
                over: false,
            }
        }

        fn receive(&mut self, p: &[u8]) {
            let (seq, plain) = open(&self.cipher, p).unwrap();
            assert_eq!(seq & FROM_SERVER, 0);
            let Some(i) = self.assembly.add(&plain[4..]).and_then(|b| Instruction::decode(&b)) else {
                return;
            };
            self.known = self.known.max(i.ack.min(self.states.len() as u64) as usize);
            if i.new == OVER {
                self.over = true;
            } else if i.new <= self.got {
                return;
            }
            assert!(i.old <= self.got && i.throwaway <= i.old);
            // The inputs from i.old on; the ones already seen are skipped.
            let mut n = i.old;
            for (_, v) in wire::fields(&i.diff).unwrap() {
                n += 1;
                let wire::Value::Bytes(one) = v else { panic!() };
                for (kind, v) in wire::fields(one).unwrap() {
                    let wire::Value::Bytes(inner) = v else { panic!() };
                    let f = wire::fields(inner).unwrap();
                    match (kind, &f[..]) {
                        (2, [(4, wire::Value::Bytes(b))]) if n > self.got => self.keys.extend_from_slice(b),
                        (3, [(5, wire::Value::Number(c)), (6, wire::Value::Number(r))]) => self.size = Some((*c, *r)),
                        (2, _) => {}
                        _ => panic!("odd input"),
                    }
                }
            }
            self.got = self.got.max(n);
            self.states.push(self.keys.clone());
        }

        /// The newest screen, as the difference from the one known to have arrived.
        fn send(&mut self) -> Vec<Vec<u8>> {
            let new = self.states.len() - 1;
            let mut inner = Vec::new();
            wire::bytes(&mut inner, 4, &self.states[new][self.states[self.known].len()..]);
            let mut one = Vec::new();
            wire::bytes(&mut one, 2, &inner);
            let mut diff = Vec::new();
            wire::bytes(&mut diff, 1, &one);
            let i = Instruction {
                old: self.known as u64,
                new: new as u64,
                ack: self.got,
                throwaway: self.known as u64,
                diff,
            }
            .encode();
            let n = i.chunks(500).len();
            let id = self.seq + 1;
            (0u16..)
                .zip(i.chunks(500))
                .map(|(k, c)| {
                    self.seq += 1;
                    let last = if usize::from(k) + 1 == n { 0x8000 } else { 0 };
                    let p = [&[0, 1, 0xff, 0xff][..], &id.to_be_bytes(), &(k | last).to_be_bytes(), c].concat();
                    seal(&self.cipher, self.seq | FROM_SERVER, &p)
                })
                .collect()
        }
    }

    #[test]
    fn everything_arrives_once_and_in_order_over_a_bad_network() {
        let mut now = Instant::now();
        let mut link = Link::new(&KEY, 80, 24, now);
        let mut server = Server::new();
        let mut term = Parser::new(NonZeroU16::new(24).unwrap(), NonZeroU16::new(80).unwrap(), 0);
        let mut typed = Vec::new();
        // The same "random" losses every time: about a third, both ways, some swapped.
        let mut dice = 12345u32;
        let mut lost = move || {
            dice = dice.wrapping_mul(1664525).wrapping_add(1013904223);
            (dice >> 16).is_multiple_of(3)
        };
        for step in 0..900 {
            if step < 300 {
                let k = [b'a' + (step % 26) as u8];
                link.keys(&k);
                typed.extend(k);
            }
            now += Duration::from_millis(40);
            for p in link.packets(now) {
                if !lost() {
                    server.receive(&p);
                }
            }
            if step % 2 == 0 {
                let mut back = server.send();
                if lost() {
                    back.reverse();
                }
                for p in back {
                    if !lost() {
                        term.process(&link.receive(&p, now).unwrap().output);
                    }
                }
            }
        }
        assert_eq!(server.keys, typed);
        assert_eq!(server.size, Some((80, 24)));
        assert!(link.waiting.is_empty());
        assert_eq!(term.screen().contents().replace('\n', ""), String::from_utf8(typed).unwrap());
    }

    #[test]
    fn a_long_paste_goes_out_in_parts() {
        let mut now = Instant::now();
        let mut link = Link::new(&KEY, 80, 24, now);
        let mut server = Server::new();
        // Doesn't compress, so it needs many packets.
        let paste: Vec<u8> = (0..4000).flat_map(|_| uuid::Uuid::new_v4().into_bytes()).collect();
        link.keys(&paste);
        let first: usize = link.packets(now).iter().map(|p| p.len()).sum();
        assert!(first < WINDOW + 2000, "{first}");
        link.sent = 0;
        link.last_sent = None;
        for _ in 0..80 {
            now += Duration::from_millis(300);
            for p in link.packets(now) {
                server.receive(&p);
            }
            for p in server.send() {
                link.receive(&p, now).unwrap();
            }
        }
        assert!(server.keys == paste, "{} of {}", server.keys.len(), paste.len());
    }

    #[test]
    fn a_stranger_is_ignored_and_closing_is_heard() {
        let now = Instant::now();
        let mut link = Link::new(&KEY, 80, 24, now);
        assert_eq!(link.receive(b"hello, is this a dns server?", now), None);
        // Its own packets, sent back to it.
        let own = link.packets(now).remove(0);
        assert_eq!(link.receive(&own, now), None);
        assert!(link.heard.is_none());
        link.close();
        let mut server = Server::new();
        for p in link.packets(now) {
            server.receive(&p);
        }
        assert!(server.over);
    }

    #[tokio::test]
    async fn a_silent_network_is_shown_and_nothing_typed_is_lost() {
        use std::sync::{Arc, Mutex};
        let far = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let at = far.local_addr().unwrap();
        let mut link = Link::new(&KEY, 80, 24, Instant::now());
        (link.quiet_after, link.hop_after) = (Duration::from_millis(250), Duration::from_millis(400));
        let (ask, asked) = mpsc::unbounded_channel();
        let (ready, answered) = tokio::sync::oneshot::channel();
        let log: Arc<Mutex<Vec<bool>>> = Default::default();
        let l2 = log.clone();
        let sink = move |ev| {
            if let TermEvent::Quiet(on) = ev {
                l2.lock().unwrap().push(on);
            }
        };
        let task = tokio::spawn(run(socket(at).await.unwrap(), at, link, asked, ready, sink));
        let mut server = Server::new();
        let mut buf = vec![0; 65536];
        let (n, first) = far.recv_from(&mut buf).await.unwrap();
        server.receive(&buf[..n]);
        for p in server.send() {
            far.send_to(&p, first).await.unwrap();
        }
        answered.await.unwrap();

        // The server falls silent; the user goes on typing.
        ask.send(Ask::Keys(b"still ".to_vec())).ok().unwrap();
        tokio::time::sleep(Duration::from_millis(600)).await;
        ask.send(Ask::Keys(b"here".to_vec())).ok().unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(*log.lock().unwrap(), [true]);

        // It is back: it answers whoever wrote last, now from another port.
        let mut last = first;
        while server.keys != b"still here" {
            let (n, from) = far.recv_from(&mut buf).await.unwrap();
            last = from;
            server.receive(&buf[..n]);
        }
        assert_ne!(last, first);
        for p in server.send() {
            far.send_to(&p, last).await.unwrap();
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(*log.lock().unwrap(), [true, false]);
        drop(ask);
        while !server.over {
            let (n, _) = far.recv_from(&mut buf).await.unwrap();
            server.receive(&buf[..n]);
        }
        task.abort();
    }
}
