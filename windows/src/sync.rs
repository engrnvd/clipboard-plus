//! Clipboard sync with paired phones over the local network. See docs/sync.md.

use crate::crypto::{self, Cipher};
use crate::deleted::Digest;
use crate::history;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read, Write},
    net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket},
    path::{Path, PathBuf},
    sync::{
        mpsc::{sync_channel, SyncSender},
        Arc, Mutex, MutexGuard,
    },
    thread,
    time::Duration,
};

pub const PORT: u16 = 47821;
pub const MAX_FRAME: usize = 12 << 20;
/// Copies made while no device was connected, sent when one does.
const OUTBOX: usize = 20;
const MAX_PEERS: usize = 8;
/// Tests stay on this machine, which also avoids firewall prompts.
const HOST: &str = if cfg!(test) { "127.0.0.1" } else { "0.0.0.0" };

pub const HELLO: u8 = 1;
const TEXT: u8 = 2;
const IMAGE: u8 = 3;
pub const PING: u8 = 4;
/// One history entry, sent when everything is synced on demand.
const ENTRY: u8 = 5;
/// Asks the other side for all its entries.
const ASK: u8 = 6;
/// Entries that were deleted: a digest and an age for each.
const DELETED: u8 = 7;
/// Entries that were pinned or unpinned: a digest, flags and an age for each.
const PINS: u8 = 8;

#[derive(Debug, Clone, PartialEq)]
pub enum Content {
    /// With `\n` line endings.
    Text(String),
    Png(Vec<u8>),
}

impl Content {
    fn parts(&self) -> (u8, &[u8]) {
        match self {
            Content::Text(text) => (TEXT, text.as_bytes()),
            Content::Png(data) => (IMAGE, data.as_slice()),
        }
    }

    /// What a deletion names the content by: the hash of its frame.
    pub fn digest(&self) -> Digest {
        let (kind, body) = self.parts();
        crypto::sha256(&[&[kind], body].concat())
    }

    fn encode(&self) -> Option<Vec<u8>> {
        let (kind, body) = self.parts();
        // Leave room for the type byte and the tag.
        (body.len() < MAX_FRAME - 32).then(|| [&[kind], body].concat())
    }

    fn decode(frame: &[u8]) -> Option<Content> {
        match frame.split_first()? {
            (&TEXT, body) => String::from_utf8(body.to_vec()).ok().map(Content::Text),
            (&IMAGE, body) => Some(Content::Png(body.to_vec())),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub pinned: bool,
    /// Milliseconds since it was copied. An age, not a time, so that the two
    /// devices' clocks need not agree.
    pub age: u64,
    pub content: Content,
}

impl Entry {
    fn encode(&self) -> Option<Vec<u8>> {
        let content = self.content.encode()?;
        let (&kind, body) = content.split_first()?;
        let head = [ENTRY, u8::from(self.pinned), kind];
        (content.len() < MAX_FRAME - 48)
            .then(|| [&head[..], &self.age.to_be_bytes(), body].concat())
    }
}

/// A frame of deletions, given as digests and the times they happened.
fn encode_deleted(deletions: &[(Digest, u64)]) -> Vec<u8> {
    let now = history::now();
    let mut frame = vec![DELETED];
    for (digest, at) in deletions {
        frame.extend_from_slice(digest);
        frame.extend_from_slice(&now.saturating_sub(*at).to_be_bytes());
    }
    frame
}

/// A pin choice: the entry, whether pinned, and when it was chosen.
pub type Pin = (Digest, bool, u64);

/// A frame of pin choices.
fn encode_pins(pins: &[Pin]) -> Vec<u8> {
    let now = history::now();
    let mut frame = vec![PINS];
    for (digest, pinned, at) in pins {
        frame.extend_from_slice(digest);
        frame.push(u8::from(*pinned));
        frame.extend_from_slice(&now.saturating_sub(*at).to_be_bytes());
    }
    frame
}

/// What a phone sent.
#[derive(Debug, PartialEq)]
pub enum Incoming {
    /// Something just copied, which goes on the clipboard.
    Copy(Content),
    /// Part of its history, which does not.
    Entry(Entry),
    SendAll,
    /// Digests of deleted entries, each with the milliseconds since.
    Deleted(Vec<(Digest, u64)>),
    /// Pin choices, each with the milliseconds since it was made.
    Pins(Vec<Pin>),
}

impl Incoming {
    fn decode(frame: &[u8]) -> Option<Incoming> {
        match frame {
            [ASK] => Some(Incoming::SendAll),
            [PINS, records @ ..] => Some(Incoming::Pins(
                records
                    .as_chunks::<41>()
                    .0
                    .iter()
                    .filter_map(|record| {
                        let (digest, rest) = record.split_at(32);
                        Some((
                            digest.try_into().ok()?,
                            rest[0] & 1 != 0,
                            u64::from_be_bytes(rest[1..].try_into().ok()?),
                        ))
                    })
                    .collect(),
            )),
            [DELETED, records @ ..] => Some(Incoming::Deleted(
                records
                    .as_chunks::<40>()
                    .0
                    .iter()
                    .filter_map(|record| {
                        let (digest, age) = record.split_at(32);
                        Some((
                            digest.try_into().ok()?,
                            u64::from_be_bytes(age.try_into().ok()?),
                        ))
                    })
                    .collect(),
            )),
            [ENTRY, flags, kind, rest @ ..] if rest.len() >= 8 => {
                let (age, body) = rest.split_at(8);
                Some(Incoming::Entry(Entry {
                    pinned: flags & 1 != 0,
                    age: u64::from_be_bytes(age.try_into().ok()?),
                    content: Content::decode(&[&[*kind], body].concat())?,
                }))
            }
            _ => Content::decode(frame).map(Incoming::Copy),
        }
    }
}

/// Who this PC is and the key paired devices share with it.
#[derive(Serialize, Deserialize)]
struct Identity {
    id: String,
    key: String,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<[u8; 32]> {
    let mut out = [0; 32];
    if text.len() != 64 || !text.is_ascii() {
        return None;
    }
    for (byte, pair) in out.iter_mut().zip(text.as_bytes().chunks(2)) {
        *byte = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(out)
}

impl Identity {
    fn new() -> Identity {
        Identity {
            id: hex(&crypto::random::<16>()),
            key: hex(&crypto::random::<32>()),
        }
    }

    fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(path, serde_json::to_vec(self)?)
    }
}

struct Peer {
    number: u64,
    name: String,
    queue: SyncSender<Vec<u8>>,
    stream: TcpStream,
}

#[derive(Default)]
struct Shared {
    key: [u8; 32],
    peers: Vec<Peer>,
    next_peer: u64,
    incoming: Vec<Incoming>,
    outbox: Vec<Vec<u8>>,
    /// Told to each phone as it connects.
    deleted: Vec<(Digest, u64)>,
    pins: Vec<Pin>,
}

type State = Arc<Mutex<Shared>>;
/// Called, from any thread, when there is something new to look at.
type Notify = Arc<dyn Fn() + Send + Sync>;

fn lock(state: &State) -> MutexGuard<'_, Shared> {
    state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub struct SyncServer {
    state: State,
    id: String,
    path: PathBuf,
    port: u16,
}

impl SyncServer {
    /// Starts listening, creating this PC's identity on first use.
    pub fn start(
        path: PathBuf,
        notify: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<SyncServer> {
        let saved: Option<Identity> = fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .filter(|identity: &Identity| unhex(&identity.key).is_some());
        let identity = match saved {
            Some(identity) => identity,
            None => {
                let identity = Identity::new();
                identity.save(&path)?;
                identity
            }
        };
        let listener = TcpListener::bind((HOST, PORT)).or_else(|_| TcpListener::bind((HOST, 0)))?;
        let port = listener.local_addr()?.port();
        let state: State = Arc::default();
        lock(&state).key = unhex(&identity.key).ok_or(io::ErrorKind::InvalidData)?;

        answer_searches(state.clone(), port);
        let (accepting, notify): (State, Notify) = (state.clone(), Arc::new(notify));
        thread::Builder::new()
            .stack_size(128 << 10)
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    let (state, notify) = (accepting.clone(), notify.clone());
                    let _ = thread::Builder::new().stack_size(128 << 10).spawn(move || {
                        let _ = serve(stream, &state, &notify);
                    });
                }
            })?;
        Ok(SyncServer {
            state,
            id: identity.id,
            path,
            port,
        })
    }

    /// What the QR code holds.
    pub fn pairing_uri(&self) -> String {
        let key = hex(&lock(&self.state).key);
        let hosts: Vec<String> = local_addresses().iter().map(ToString::to_string).collect();
        let name: String = std::env::var("COMPUTERNAME")
            .unwrap_or_else(|_| "PC".into())
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .collect();
        format!(
            "keyboardplus://pair?v=1&id={}&key={key}&port={}&hosts={}&name={name}",
            self.id,
            self.port,
            hosts.join(",")
        )
    }

    pub fn devices(&self) -> Vec<String> {
        lock(&self.state)
            .peers
            .iter()
            .map(|p| p.name.clone())
            .collect()
    }

    pub fn send(&self, content: &Content) {
        let Some(frame) = content.encode() else {
            return;
        };
        let mut shared = lock(&self.state);
        if shared.peers.is_empty() {
            shared.outbox.push(frame);
            if shared.outbox.len() > OUTBOX {
                shared.outbox.remove(0);
            }
            return;
        }
        for peer in &shared.peers {
            // A device too far behind to take more is dropped by its writer.
            let _ = peer.queue.try_send(frame.clone());
        }
    }

    /// Takes the record of deletions, telling connected phones about `new` ones.
    pub fn set_deleted(&self, all: &[(Digest, u64)], new: &[(Digest, u64)]) {
        let mut shared = lock(&self.state);
        shared.deleted = all.to_vec();
        // A copy still waiting for a phone must not arrive after its deletion.
        shared
            .outbox
            .retain(|frame| !all.iter().any(|d| d.0 == crypto::sha256(frame)));
        if !new.is_empty() {
            for peer in &shared.peers {
                let _ = peer.queue.try_send(encode_deleted(new));
            }
        }
    }

    /// Takes the pin choices to tell phones as they connect.
    pub fn set_pins(&self, all: Vec<Pin>) {
        lock(&self.state).pins = all;
    }

    /// Tells connected phones of a choice just made. A pinned entry goes with
    /// it, for a phone that does not have it.
    pub fn send_pin(&self, pin: Pin, entry: Option<Entry>) {
        let entry = entry.and_then(|e| e.encode());
        for peer in &lock(&self.state).peers {
            if let Some(frame) = &entry {
                let _ = peer.queue.try_send(frame.clone());
            }
            let _ = peer.queue.try_send(encode_pins(&[pin]));
        }
    }

    /// Sends history entries to every connected phone, and with `ask` requests
    /// theirs. Works on its own thread, reading entries as it goes.
    pub fn send_all<I>(&self, entries: I, ask: bool)
    where
        I: Iterator<Item = Entry> + Clone + Send + 'static,
    {
        for peer in &lock(&self.state).peers {
            let (queue, entries) = (peer.queue.clone(), entries.clone());
            let _ = thread::Builder::new().stack_size(64 << 10).spawn(move || {
                for frame in entries.filter_map(|e| e.encode()) {
                    if queue.send(frame).is_err() {
                        return;
                    }
                }
                if ask {
                    let _ = queue.send(vec![ASK]);
                }
            });
        }
    }

    pub fn take_incoming(&self) -> Vec<Incoming> {
        std::mem::take(&mut lock(&self.state).incoming)
    }

    /// Changes the key, so every paired device has to scan again.
    pub fn unlink(&self) -> io::Result<()> {
        let identity = Identity {
            id: self.id.clone(),
            key: hex(&crypto::random::<32>()),
        };
        identity.save(&self.path)?;
        let mut shared = lock(&self.state);
        shared.key = unhex(&identity.key).ok_or(io::ErrorKind::InvalidData)?;
        shared.outbox.clear();
        for peer in shared.peers.drain(..) {
            let _ = peer.stream.shutdown(Shutdown::Both);
        }
        Ok(())
    }
}

/// This PC's IPv4 addresses, the one used for the internet first.
fn local_addresses() -> Vec<IpAddr> {
    let mut addresses = Vec::new();
    // Connecting a UDP socket picks a route without sending anything.
    if let Ok(socket) = UdpSocket::bind("0.0.0.0:0") {
        if socket.connect("192.0.2.1:9").is_ok() {
            addresses.extend(socket.local_addr().map(|a| a.ip()));
        }
    }
    let host = std::env::var("COMPUTERNAME").unwrap_or_default();
    if let Ok(found) = (host.as_str(), 0).to_socket_addrs() {
        addresses.extend(found.map(|a: SocketAddr| a.ip()));
    }
    let mut unique = Vec::new();
    for address in addresses {
        let usable = matches!(address, IpAddr::V4(v4) if !v4.is_loopback() && !v4.is_link_local() && !v4.is_unspecified());
        if usable && !unique.contains(&address) {
            unique.push(address);
        }
    }
    unique.truncate(6);
    unique
}

/// Lets a paired phone find this PC again after its address changes.
fn answer_searches(state: State, port: u16) {
    let Ok(socket) = UdpSocket::bind((HOST, port)) else {
        return;
    };
    let _ = thread::Builder::new().stack_size(64 << 10).spawn(move || {
        let mut buffer = [0; 32];
        loop {
            let Ok((length, from)) = socket.recv_from(&mut buffer) else {
                thread::sleep(Duration::from_secs(1));
                continue;
            };
            let wanted = [b"CBPD".as_slice(), &crypto::sha256(&lock(&state).key)[..8]].concat();
            if buffer[..length] == wanted[..] {
                let _ = socket.send_to(&wanted, from);
            }
        }
    });
}

pub fn read_frame(
    stream: &mut impl Read,
    cipher: &mut Cipher,
    limit: usize,
) -> io::Result<Vec<u8>> {
    let mut length = [0; 4];
    stream.read_exact(&mut length)?;
    let length = u32::from_be_bytes(length) as usize;
    if length > limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut sealed = vec![0; length];
    stream.read_exact(&mut sealed)?;
    cipher
        .open(&sealed)
        .ok_or_else(|| io::ErrorKind::InvalidData.into())
}

pub fn write_frame(stream: &mut impl Write, cipher: &mut Cipher, plain: &[u8]) -> io::Result<()> {
    let sealed = cipher.seal(plain);
    stream.write_all(&(sealed.len() as u32).to_be_bytes())?;
    stream.write_all(&sealed)
}

/// The cipher for one direction of a connection.
pub fn direction(key: &[u8; 32], label: &[u8], phone: &[u8], pc: &[u8]) -> Cipher {
    Cipher::new(&crypto::hmac_sha256(key, &[label, phone, pc].concat()))
}

/// Talks to one phone until it goes away.
fn serve(mut stream: TcpStream, state: &State, notify: &Notify) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(Duration::from_secs(30)))?;
    let mut opening = [0; 20];
    stream.read_exact(&mut opening)?;
    if &opening[..4] != b"CBP1" {
        return Ok(());
    }
    let key = lock(state).key;
    let nonce = crypto::random::<16>();
    stream.write_all(&nonce)?;
    let mut receive = direction(&key, b"c2s", &opening[4..], &nonce);
    let mut send = direction(&key, b"s2c", &opening[4..], &nonce);

    // Only a holder of the key can produce a valid first frame.
    let hello = read_frame(&mut stream, &mut receive, 1024)?;
    let Some((&HELLO, name)) = hello.split_first() else {
        return Ok(());
    };
    let name: String = String::from_utf8_lossy(name).chars().take(40).collect();
    let own = std::env::var("COMPUTERNAME").unwrap_or_default();
    write_frame(&mut stream, &mut send, &[&[HELLO], own.as_bytes()].concat())?;

    let (queue, outgoing) = sync_channel::<Vec<u8>>(OUTBOX + 4);
    let mut writer = stream.try_clone()?;
    thread::Builder::new().stack_size(64 << 10).spawn(move || {
        for frame in outgoing {
            if write_frame(&mut writer, &mut send, &frame).is_err() {
                break;
            }
        }
        let _ = writer.shutdown(Shutdown::Both);
    })?;

    let number = {
        let mut shared = lock(state);
        // The key may have been replaced while we were shaking hands.
        if shared.key != key || shared.peers.len() >= MAX_PEERS {
            return Ok(());
        }
        if !shared.deleted.is_empty() {
            let _ = queue.try_send(encode_deleted(&shared.deleted));
        }
        for frame in shared.outbox.drain(..) {
            let _ = queue.try_send(frame);
        }
        // After the waiting copies, which the choices may be about.
        if !shared.pins.is_empty() {
            let _ = queue.try_send(encode_pins(&shared.pins));
        }
        shared.next_peer += 1;
        let number = shared.next_peer;
        shared.peers.push(Peer {
            number,
            name,
            queue: queue.clone(),
            stream: stream.try_clone()?,
        });
        number
    };
    notify();

    // The phone pings every 45 seconds.
    stream.set_read_timeout(Some(Duration::from_secs(120)))?;
    while let Ok(frame) = read_frame(&mut stream, &mut receive, MAX_FRAME) {
        if frame.first() == Some(&PING) {
            let _ = queue.try_send(vec![PING]);
        } else if let Some(incoming) = Incoming::decode(&frame) {
            lock(state).incoming.push(incoming);
            notify();
        }
    }
    lock(state).peers.retain(|p| p.number != number);
    let _ = stream.shutdown(Shutdown::Both);
    notify();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait<T>(mut check: impl FnMut() -> Option<T>) -> T {
        for _ in 0..200 {
            if let Some(value) = check() {
                return value;
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("timed out");
    }

    fn connect(port: u16, key: &[u8; 32]) -> io::Result<(TcpStream, Cipher, Cipher)> {
        let mut stream = TcpStream::connect(("127.0.0.1", port))?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        let nonce = [7; 16];
        stream.write_all(b"CBP1")?;
        stream.write_all(&nonce)?;
        let mut theirs = [0; 16];
        stream.read_exact(&mut theirs)?;
        let mut send = direction(key, b"c2s", &nonce, &theirs);
        let mut receive = direction(key, b"s2c", &nonce, &theirs);
        write_frame(&mut stream, &mut send, b"\x01test phone")?;
        let hello = read_frame(&mut stream, &mut receive, 1024)?;
        assert_eq!(hello[0], HELLO);
        Ok((stream, send, receive))
    }

    #[test]
    fn exchanges_copies_with_a_paired_device_only() {
        let path = std::env::temp_dir().join(format!("cbp-sync-{}.json", std::process::id()));
        let sync = SyncServer::start(path.clone(), || {}).unwrap();
        let key = lock(&sync.state).key;
        assert!(sync.pairing_uri().contains(&hex(&key)));
        assert!(connect(sync.port, &[0; 32]).is_err());

        // Copied before the phone connected, so it waits.
        sync.send(&Content::Text("earlier".into()));
        let (mut stream, mut send, mut receive) = connect(sync.port, &key).unwrap();
        let frame = read_frame(&mut stream, &mut receive, MAX_FRAME).unwrap();
        assert_eq!(
            Content::decode(&frame),
            Some(Content::Text("earlier".into()))
        );
        assert_eq!(
            wait(|| Some(sync.devices()).filter(|d| !d.is_empty())),
            ["test phone"]
        );

        write_frame(&mut stream, &mut send, b"\x02from the phone").unwrap();
        let got = wait(|| Some(sync.take_incoming()).filter(|i| !i.is_empty()));
        assert_eq!(
            got,
            [Incoming::Copy(Content::Text("from the phone".into()))]
        );

        // Everything on demand: more entries than the live queue holds.
        let entry = |n: u64| Entry {
            pinned: n % 2 == 0,
            age: n,
            content: Content::Text(n.to_string()),
        };
        sync.send_all((0..50).map(entry), true);
        for n in 0..50 {
            let frame = read_frame(&mut stream, &mut receive, MAX_FRAME).unwrap();
            assert_eq!(Incoming::decode(&frame), Some(Incoming::Entry(entry(n))));
        }
        assert_eq!(
            read_frame(&mut stream, &mut receive, MAX_FRAME).unwrap(),
            [ASK]
        );
        write_frame(&mut stream, &mut send, &[ASK]).unwrap();
        let got = wait(|| Some(sync.take_incoming()).filter(|i| !i.is_empty()));
        assert_eq!(got, [Incoming::SendAll]);

        // A deletion goes out at once, and again to a phone that connects later.
        let gone = Content::Text("gone".into()).digest();
        let at = history::now() - 1000;
        sync.set_deleted(&[(gone, at)], &[(gone, at)]);
        let deletion = |frame: Vec<u8>| match Incoming::decode(&frame) {
            Some(Incoming::Deleted(records)) => {
                assert_eq!(records.len(), 1);
                assert_eq!(records[0].0, gone);
                assert!(records[0].1 >= 1000);
            }
            other => panic!("{other:?}"),
        };
        deletion(read_frame(&mut stream, &mut receive, MAX_FRAME).unwrap());
        let (mut later, _, mut theirs) = connect(sync.port, &key).unwrap();
        deletion(read_frame(&mut later, &mut theirs, MAX_FRAME).unwrap());

        let pin = (gone, true, history::now() - 1000);
        sync.set_pins(vec![pin]);
        sync.send_pin(pin, None);
        let pinned = |frame: Vec<u8>| match Incoming::decode(&frame) {
            Some(Incoming::Pins(pins)) => {
                assert_eq!((pins[0].0, pins[0].1), (gone, true));
                assert!(pins[0].2 >= 1000);
            }
            other => panic!("{other:?}"),
        };
        pinned(read_frame(&mut stream, &mut receive, MAX_FRAME).unwrap());
        let (mut last, _, mut theirs) = connect(sync.port, &key).unwrap();
        deletion(read_frame(&mut last, &mut theirs, MAX_FRAME).unwrap());
        pinned(read_frame(&mut last, &mut theirs, MAX_FRAME).unwrap());

        sync.unlink().unwrap();
        assert!(read_frame(&mut stream, &mut receive, MAX_FRAME).is_err());
        assert!(connect(sync.port, &key).is_err());
        fs::remove_file(path).unwrap();
    }
}
