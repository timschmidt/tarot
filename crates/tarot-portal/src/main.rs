//! Tarot's backend for xdg-desktop-portal: what sandboxed apps may ask of the phone.
//!
//! Tarot starts this program and gives it a private socket. Only xdg-desktop-portal is
//! heard on the bus, and only Tarot on the socket. docs/PORTALS.md says which portals
//! are answered here and why.
mod apps;
mod ask;
mod desk;
mod files;
mod inhibit;
mod notify;
mod settings;
mod shell;

use anyhow::{Context, Result};
use desk::Desk;
use futures_lite::StreamExt;
use std::{os::fd::OwnedFd, sync::Arc};

/// Portal results: names and values.
type Results = std::collections::HashMap<String, zbus::zvariant::OwnedValue>;

const NAME: &str = "org.freedesktop.impl.portal.desktop.tarot";
const PATH: &str = "/org/freedesktop/portal/desktop";

/// The numbers a portal answers with.
const DONE: u32 = 0;
const CANCELLED: u32 = 1;
const FAILED: u32 = 2;

async fn serve(desk: Arc<Desk>) -> Result<zbus::Connection> {
    let connection = zbus::connection::Builder::session()?
        .serve_at(PATH, settings::Settings(desk.clone()))?
        .serve_at(PATH, ask::Screenshot(desk.clone()))?
        .serve_at(PATH, ask::Access(desk.clone()))?
        .serve_at(PATH, ask::AppChooser(desk.clone()))?
        .serve_at(PATH, files::FileChooser(desk.clone()))?
        .serve_at(PATH, inhibit::Inhibit::new(desk.clone()))?
        .serve_at(PATH, notify::Notification::new(desk.clone()))?
        .build()
        .await
        .context("connecting to the session bus")?;
    // Everything listens before anybody can call.
    let bus = zbus::fdo::DBusProxy::new(&connection).await?;
    let mut owners = bus
        .receive_name_owner_changed_with_args(&[(0, desk::FRONTEND)])
        .await?;
    let watched = desk.clone();
    let executor = connection.executor().clone();
    let gone = async move {
        while owners.next().await.is_some() {
            watched.frontend_gone();
        }
        // The bus is gone. Tarot starts this program anew if there is another.
        std::process::exit(1);
    };
    executor.spawn(gone, "frontend").detach();
    executor
        .spawn(
            settings::follow_look(connection.clone(), desk.clone()),
            "look",
        )
        .detach();
    executor
        .spawn(inhibit::follow_lock(connection.clone(), desk), "lock")
        .detach();
    notify::follow(&connection).await?;
    connection
        .request_name_with_flags(NAME, zbus::fdo::RequestNameFlags::DoNotQueue.into())
        .await
        .context("claiming the backend's name")?;
    Ok(connection)
}

fn run(socket: OwnedFd) -> Result<()> {
    // Another program of this user must not take the socket out of this one.
    rustix::process::set_dumpable_behavior(rustix::process::DumpableBehavior::NotDumpable)?;
    let desk = Arc::new(Desk::new(shell::Shell::new(socket)));
    let _connection = futures_lite::future::block_on(serve(desk.clone()))?;
    // Ends when Tarot does, and with it every inhibitor and dialog.
    desk.shell.listen()
}

fn main() -> std::process::ExitCode {
    let result = match shell::inherited() {
        Some(socket) => run(socket),
        None => {
            eprintln!("tarot-portal is started by Tarot, not by hand.");
            return std::process::ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("tarot-portal: {error:#}");
            std::process::ExitCode::FAILURE
        }
    }
}
