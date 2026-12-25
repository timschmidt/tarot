//! Whether an assistive program is running, and whether the session is locked.
//!
//! One thread waits in a read on the session bus. It asks for two or three signals that come
//! only when somebody turns assistive programs on or off, or locks the phone, so it sleeps
//! for the rest of the session. It never starts the accessibility bus.
use crate::{Shared, Side};
use anyhow::{Context as _, Result, bail, ensure};
use serde::Serialize;
use std::{
    collections::HashMap,
    future::Future,
    io::{self, Read, Write},
    num::NonZeroU32,
    os::{
        fd::OwnedFd,
        linux::net::SocketAddrExt,
        unix::net::{SocketAddr, UnixStream},
    },
    pin::pin,
    sync::{Arc, Mutex, atomic::Ordering},
    task::{Context, Poll, Waker},
    time::Duration,
};
use zbus::{
    address::{Transport, transport::UnixSocket},
    connection::socket::ReadHalf,
    message::{Builder, Flags, Message, Type},
    zvariant::DynamicType,
};

const BUS: &str = "org.freedesktop.DBus";
const A11Y: &str = "org.a11y.Bus";
const STATUS: &str = "org.a11y.Status";
/// The shell's own name. Tarot's programs ask it whether the session is locked.
pub const NAME: &str = "org.tarot.Access";
const PATH: &str = "/org/tarot/Access";
/// A bus that is not read must not hold up the shell.
const WRITE_LIMIT: Duration = Duration::from_millis(200);

/// Messages to the bus, from any thread.
#[derive(Debug)]
pub struct Writer(Mutex<UnixStream>);
impl Writer {
    fn send(&self, message: &Message) -> Result<NonZeroU32> {
        self.0.lock().unwrap().write_all(message.data())?;
        Ok(message.primary_header().serial_num())
    }
    /// Tell Tarot's programs that the session was locked or unlocked.
    pub fn locked(&self, locked: bool) -> Result<()> {
        self.send(&Message::signal(PATH, NAME, "Locked")?.build(&locked)?)?;
        Ok(())
    }
}

/// zbus's own message decoder over a socket whose reads wait.
#[derive(Debug)]
struct Reader(UnixStream);
#[async_trait::async_trait]
impl ReadHalf for Reader {
    async fn recvmsg(&mut self, buffer: &mut [u8]) -> io::Result<(usize, Vec<OwnedFd>)> {
        // Nothing asked for here carries a file, and the bus was not told that we take them.
        self.0.read(buffer).map(|count| (count, Vec::new()))
    }
}
impl Reader {
    fn next(&mut self) -> Result<Message> {
        let (mut bytes, mut files) = (Vec::new(), Vec::new());
        let message = pin!(self.receive_message(0, &mut bytes, &mut files));
        match message.poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(message) => Ok(message?),
            Poll::Pending => bail!("a read did not wait"),
        }
    }
}

fn connect() -> Result<UnixStream> {
    // Only the session's own statement counts: a program started for a test must not find
    // its way to the bus of the person's desktop.
    let address = std::env::var("DBUS_SESSION_BUS_ADDRESS")?;
    let mut last = anyhow::anyhow!("no local session bus");
    for address in address.split(';') {
        let address: zbus::Address = address.try_into()?;
        let Transport::Unix(unix) = address.transport() else {
            continue;
        };
        let target = match unix.path() {
            UnixSocket::File(path) => SocketAddr::from_pathname(path)?,
            UnixSocket::Abstract(name) => SocketAddr::from_abstract_name(name.as_encoded_bytes())?,
            _ => continue,
        };
        match UnixStream::connect_addr(&target) {
            Ok(stream) => return Ok(stream),
            Err(error) => last = error.into(),
        }
    }
    Err(last)
}

/// The bus knows who is at the other end of the socket; it only wants to be told so.
fn authenticate(stream: &mut UnixStream) -> Result<()> {
    let user: String = rustix::process::geteuid()
        .as_raw()
        .to_string()
        .bytes()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    stream.write_all(format!("\0AUTH EXTERNAL {user}\r\n").as_bytes())?;
    let mut line = Vec::new();
    while !line.ends_with(b"\r\n") {
        ensure!(line.len() < 1024, "the session bus did not answer");
        let mut byte = [0];
        stream.read_exact(&mut byte)?;
        line.push(byte[0]);
    }
    ensure!(line.starts_with(b"OK "), "the session bus refused us");
    stream.write_all(b"BEGIN\r\n")?;
    Ok(())
}

fn call<B: Serialize + DynamicType>(
    destination: &str,
    path: &str,
    interface: &str,
    member: &str,
    body: &B,
) -> Result<Message> {
    let builder: Builder<'_> = Message::method_call(path, member)?
        .destination(destination)?
        .interface(interface)?
        .with_flags(Flags::NoAutoStart)?;
    Ok(builder.build(body)?)
}
/// What an answer is about.
#[derive(Clone, Copy, PartialEq)]
enum Question {
    Enabled,
    Locked,
}

/// Until the session bus is gone.
pub fn watch(shared: &Arc<Shared>) -> Result<()> {
    let mut stream = connect()?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(WRITE_LIMIT))?;
    authenticate(&mut stream)?;
    stream.set_read_timeout(None)?;
    let writer = Arc::new(Writer(Mutex::new(stream.try_clone()?)));
    let mut reader = Reader(stream);
    let ask = |member: &str, body: &str| -> Result<()> {
        writer.send(&call(BUS, "/org/freedesktop/DBus", BUS, member, &body)?)?;
        Ok(())
    };
    writer.send(&call(BUS, "/org/freedesktop/DBus", BUS, "Hello", &())?)?;
    let owner = |name: &str| {
        format!(
            "type='signal',sender='{BUS}',interface='{BUS}',member='NameOwnerChanged',arg0='{name}'"
        )
    };
    ask("AddMatch", &owner(A11Y))?;
    ask(
        "AddMatch",
        &format!("type='signal',sender='{A11Y}',path='/org/a11y/bus',member='PropertiesChanged'"),
    )?;
    match shared.side {
        Side::Shell => {
            writer.send(&call(
                BUS,
                "/org/freedesktop/DBus",
                BUS,
                "RequestName",
                // Do not wait for another shell on this bus to give it up.
                &(NAME, 4_u32),
            )?)?;
            *shared.writer.lock().unwrap() = Some(writer.clone());
        }
        Side::Program => {
            ask("AddMatch", &owner(NAME))?;
            ask(
                "AddMatch",
                &format!("type='signal',sender='{NAME}',path='{PATH}',member='Locked'"),
            )?;
        }
        Side::Locker => {}
    }
    let enabled = || {
        call(
            A11Y,
            "/org/a11y/bus",
            "org.freedesktop.DBus.Properties",
            "Get",
            &(STATUS, "IsEnabled"),
        )
    };
    let locked = || call(NAME, PATH, NAME, "IsLocked", &());
    let mut asked: HashMap<NonZeroU32, Question> = HashMap::new();
    // The lock comes first, so that a program that starts under it shows nothing.
    if shared.side == Side::Program {
        asked.insert(writer.send(&locked()?)?, Question::Locked);
    }
    asked.insert(writer.send(&enabled()?)?, Question::Enabled);
    loop {
        let message = reader.next().context("the session bus is gone")?;
        let header = message.header();
        let answered = header
            .reply_serial()
            .and_then(|serial| asked.remove(&serial));
        match (message.message_type(), answered) {
            (Type::MethodReturn, Some(Question::Enabled)) => {
                let body = message.body();
                let on = matches!(
                    body.deserialize::<zbus::zvariant::Value<'_>>(),
                    Ok(zbus::zvariant::Value::Bool(true))
                );
                shared.enable(on);
            }
            // Nobody holds the accessibility bus.
            (Type::Error, Some(Question::Enabled)) => shared.enable(false),
            (Type::MethodReturn, Some(Question::Locked)) => {
                shared.lock(message.body().deserialize::<bool>().unwrap_or(true));
            }
            // Not in a Tarot session.
            (Type::Error, Some(Question::Locked)) => shared.lock(false),
            (Type::Signal, _) => match header.member().map(|member| member.as_str()) {
                Some("NameOwnerChanged") => {
                    let body = message.body();
                    let Ok((name, _, _)) = body.deserialize::<(&str, &str, &str)>() else {
                        continue;
                    };
                    if name == A11Y {
                        asked.insert(writer.send(&enabled()?)?, Question::Enabled);
                    } else if name == NAME && shared.side == Side::Program {
                        asked.insert(writer.send(&locked()?)?, Question::Locked);
                    }
                }
                Some("PropertiesChanged") => {
                    asked.insert(writer.send(&enabled()?)?, Question::Enabled);
                }
                Some("Locked") if shared.side == Side::Program => {
                    // At once when it is locked; an unlocked phone says so itself.
                    if message.body().deserialize::<bool>().unwrap_or(true) {
                        shared.lock(true);
                    }
                    asked.insert(writer.send(&locked()?)?, Question::Locked);
                }
                _ => {}
            },
            (Type::MethodCall, _) => {
                let known = shared.side == Side::Shell
                    && header.interface().map(|name| name.as_str()) == Some(NAME)
                    && header.member().map(|name| name.as_str()) == Some("IsLocked");
                let answer = if known {
                    Message::method_return(&header)?
                        .build(&shared.locked.load(Ordering::Acquire))?
                } else {
                    Message::error(&header, "org.freedesktop.DBus.Error.UnknownMethod")?
                        .build(&"no such method")?
                };
                writer.send(&answer)?;
            }
            _ => {}
        }
    }
}
