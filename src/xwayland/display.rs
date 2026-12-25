//! An X11 display number, its lock file and its two sockets, held by Tarot while
//! no X server runs. Only this user can use them: the socket file has mode 0600,
//! and Xwayland admits only its own user on the abstract socket, which has no
//! permissions of its own.
use anyhow::{Context, Result, ensure};
use rustix::{
    io::Errno,
    net::{
        AddressFamily, SocketAddrUnix, SocketFlags, SocketType, accept_with, bind, connect, listen,
        socket_with,
    },
};
use std::{
    fs,
    io::{Read, Write},
    os::{
        fd::OwnedFd,
        unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    },
    path::{Path, PathBuf},
};

const HIGHEST: u32 = 32;

pub struct Display {
    name: String,
    listeners: Vec<OwnedFd>,
    socket: SocketFile,
    _lock: LockFile,
}

impl Display {
    /// Take the first free display number. `tmp` is `/tmp`, where every X11
    /// program looks.
    pub fn claim(tmp: &Path) -> Result<Self> {
        let folder = tmp.join(".X11-unix");
        prepare(&folder)?;
        let mut last = None;
        for number in 0..=HIGHEST {
            match Self::try_claim(tmp, &folder, number) {
                Ok(display) => return Ok(display),
                Err(error) => last = Some(error),
            }
        }
        Err(last.unwrap()).context("no free X11 display")
    }

    fn try_claim(tmp: &Path, folder: &Path, number: u32) -> Result<Self> {
        let path = folder.join(format!("X{number}"));
        // First the abstract socket: it is freed with its owner, so taking it
        // proves that no live server of this number uses one.
        let abstract_socket = new_socket()?;
        bind(
            &abstract_socket,
            &SocketAddrUnix::new_abstract_name(path.as_os_str().as_encoded_bytes())?,
        )
        .context("display is in use")?;
        let lock = LockFile::create(tmp.join(format!(".X{number}-lock")))?;
        remove_stale(&path)?;
        let file_socket = new_socket()?;
        bind(&file_socket, &SocketAddrUnix::new(&path)?).context("binding the X11 socket")?;
        let socket = SocketFile::new(path)?;
        // Before listening nobody can connect, so there is no open moment.
        fs::set_permissions(&socket.path, fs::Permissions::from_mode(0o600))?;
        listen(&file_socket, 16)?;
        listen(&abstract_socket, 16)?;
        Ok(Self {
            name: format!(":{number}"),
            listeners: vec![file_socket, abstract_socket],
            socket,
            _lock: lock,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn listeners(&self) -> &[OwnedFd] {
        &self.listeners
    }

    /// Hang up on programs that wait for a server which does not start.
    pub fn refuse_waiting(&self) {
        for listener in &self.listeners {
            while accept_with(listener, SocketFlags::CLOEXEC).is_ok() {}
        }
    }

    /// A program is connected. When that cannot be told, say yes.
    pub fn in_use(&self) -> bool {
        fs::read_to_string("/proc/net/unix")
            .map_or(true, |table| connected(&table, &self.socket.path))
    }
}

fn new_socket() -> rustix::io::Result<OwnedFd> {
    socket_with(
        AddressFamily::UNIX,
        SocketType::STREAM,
        SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
        None,
    )
}

/// The kernel's table names a server's end of a connection after the socket that
/// accepted it: `Num: RefCount Protocol Flags Type St Inode Path`, where state
/// 03 is connected and 02 waits to be accepted.
fn connected(table: &str, socket: &Path) -> bool {
    let socket = socket.to_string_lossy();
    table.lines().any(|line| {
        let mut fields = line.split_ascii_whitespace().skip(5);
        matches!(fields.next(), Some("02" | "03"))
            && fields
                .nth(1)
                .is_some_and(|path| path.strip_prefix('@').unwrap_or(path) == socket)
    })
}

/// Another user could swap sockets in a folder of theirs, or in one that anyone
/// may write without the sticky bit.
fn prepare(folder: &Path) -> Result<()> {
    match fs::DirBuilder::new().mode(0o1777).create(folder) {
        Ok(()) => fs::set_permissions(folder, fs::Permissions::from_mode(0o1777))?,
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error).context("creating the X11 socket folder"),
    }
    let metadata = fs::symlink_metadata(folder)?;
    ensure!(
        metadata.is_dir()
            && (metadata.uid() == 0 || metadata.uid() == own_uid())
            && (metadata.mode() & 0o022 == 0 || metadata.mode() & 0o1000 != 0),
        "{} is not safe to use",
        folder.display()
    );
    Ok(())
}

fn own_uid() -> u32 {
    rustix::process::getuid().as_raw()
}

/// Remove a socket that a crashed session of this user left, and no other.
fn remove_stale(path: &Path) -> Result<()> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    ensure!(
        metadata.file_type().is_socket() && metadata.uid() == own_uid(),
        "display is in use"
    );
    let probe = new_socket()?;
    ensure!(
        connect(&probe, &SocketAddrUnix::new(path)?) == Err(Errno::CONNREFUSED),
        "display is in use"
    );
    fs::remove_file(path)?;
    Ok(())
}

/// The socket's file, removed with it unless somebody replaced it.
struct SocketFile {
    path: PathBuf,
    inode: u64,
}

impl SocketFile {
    fn new(path: PathBuf) -> Result<Self> {
        let inode = fs::symlink_metadata(&path)?.ino();
        Ok(Self { path, inode })
    }
}

impl Drop for SocketFile {
    fn drop(&mut self) {
        if fs::symlink_metadata(&self.path).is_ok_and(|m| m.ino() == self.inode) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// `/tmp/.X0-lock`, by which X servers agree on numbers: the owner's process
/// number in ten columns.
struct LockFile {
    path: PathBuf,
    content: String,
}

impl LockFile {
    fn create(path: PathBuf) -> Result<Self> {
        let content = format!("{:>10}\n", std::process::id());
        for _ in 0..2 {
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o444)
                .open(&path)
            {
                Ok(mut file) => {
                    let lock = Self { path, content };
                    file.write_all(lock.content.as_bytes())?;
                    return Ok(lock);
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    ensure!(abandoned(&path), "display is locked");
                    fs::remove_file(&path)?;
                }
                Err(error) => return Err(error).context("creating the X11 lock file"),
            }
        }
        anyhow::bail!("display is locked")
    }
}

impl Drop for LockFile {
    fn drop(&mut self) {
        if fs::read_to_string(&self.path).is_ok_and(|content| content == self.content) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// This user's lock file names a process that no longer exists.
fn abandoned(path: &Path) -> bool {
    let read = || -> std::io::Result<String> {
        let mut content = String::new();
        let file = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)?;
        if file.metadata()?.uid() != own_uid() {
            return Err(std::io::ErrorKind::PermissionDenied.into());
        }
        file.take(32).read_to_string(&mut content)?;
        Ok(content)
    };
    read()
        .ok()
        .and_then(|content| content.trim().parse::<i32>().ok())
        .filter(|pid| *pid > 0)
        .and_then(rustix::process::Pid::from_raw)
        .is_some_and(|pid| rustix::process::test_kill_process(pid) == Err(Errno::SRCH))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixStream;

    #[test]
    fn numbers_are_shared_out_and_given_back() {
        let tmp = tempfile::tempdir().unwrap();
        let first = Display::claim(tmp.path()).unwrap();
        let second = Display::claim(tmp.path()).unwrap();
        assert_eq!((first.name(), second.name()), (":0", ":1"));
        let socket = tmp.path().join(".X11-unix/X0");
        assert_eq!(fs::metadata(&socket).unwrap().mode() & 0o777, 0o600);
        assert!(tmp.path().join(".X0-lock").exists());
        assert!(!first.in_use());
        let program = UnixStream::connect(&socket).unwrap();
        assert!(first.in_use() && !second.in_use());
        first.refuse_waiting();
        drop(program);
        assert!(!first.in_use());
        drop(first);
        assert!(!socket.exists() && !tmp.path().join(".X0-lock").exists());
        // A program that another test starts just now holds copies of our sockets until it runs.
        let free = (0..500).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            Display::claim(tmp.path()).unwrap().name() == ":0"
        });
        assert!(free, "the number is not given back");
    }

    #[test]
    fn only_abandoned_files_are_removed() {
        let tmp = tempfile::tempdir().unwrap();
        prepare(&tmp.path().join(".X11-unix")).unwrap();
        // Left by a crashed session: nobody listens and the process is gone.
        let socket = tmp.path().join(".X11-unix/X0");
        drop(std::os::unix::net::UnixListener::bind(&socket).unwrap());
        // As above, a program just being started can hold a copy for a moment.
        while UnixStream::connect(&socket).is_ok() {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        fs::write(tmp.path().join(".X0-lock"), format!("{:>10}\n", i32::MAX)).unwrap();
        // A server without a lock file, and a lock of a living process.
        let live = std::os::unix::net::UnixListener::bind(tmp.path().join(".X11-unix/X1")).unwrap();
        let held = format!("{:>10}\n", std::process::id());
        fs::write(tmp.path().join(".X2-lock"), &held).unwrap();
        let displays: Vec<_> = (0..2)
            .map(|_| Display::claim(tmp.path()).unwrap())
            .collect();
        assert_eq!((displays[0].name(), displays[1].name()), (":0", ":3"));
        assert!(live.local_addr().is_ok() && !tmp.path().join(".X1-lock").exists());
        assert_eq!(
            fs::read_to_string(tmp.path().join(".X2-lock")).unwrap(),
            held
        );
    }

    #[test]
    fn a_folder_open_to_everyone_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let folder = tmp.path().join(".X11-unix");
        fs::create_dir(&folder).unwrap();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o777)).unwrap();
        assert!(Display::claim(tmp.path()).is_err());
        fs::remove_dir(&folder).unwrap();
        std::os::unix::fs::symlink(tmp.path(), &folder).unwrap();
        assert!(Display::claim(tmp.path()).is_err());
    }

    #[test]
    fn listening_alone_is_not_a_connection() {
        let table = "Num       RefCount Protocol Flags    Type St Inode Path\n\
            0000000000000000: 00000002 00000000 00010000 0001 01 10 @/tmp/.X11-unix/X5\n\
            0000000000000000: 00000003 00000000 00000000 0001 03 11 @/tmp/.X11-unix/X51\n";
        assert!(!connected(table, Path::new("/tmp/.X11-unix/X5")));
        assert!(connected(table, Path::new("/tmp/.X11-unix/X51")));
    }
}
