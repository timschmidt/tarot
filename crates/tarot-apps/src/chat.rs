//! Chat accounts, which the phone service holds through libpurple.
use anyhow::{Context, Result};
use zbus::blocking::{Connection, Proxy};

const NAME: &str = "org.tarot.PhoneService";
const PATH: &str = "/org/tarot/Chat";
const INTERFACE: &str = "org.tarot.Chat";

pub use crate::service::network;

#[derive(Clone, Debug, PartialEq)]
pub struct Account {
    pub protocol: String,
    pub user: String,
    pub state: String,
}

fn proxy() -> Result<Proxy<'static>> {
    let bus = Connection::session()?;
    Ok(Proxy::new(&bus, NAME, PATH, INTERFACE)?)
}

fn plain(error: zbus::Error) -> anyhow::Error {
    match error {
        zbus::Error::MethodError(_, Some(text), _) => anyhow::anyhow!(text),
        zbus::Error::FDO(error) => match *error {
            zbus::fdo::Error::Failed(text) => anyhow::anyhow!(text),
            other => anyhow::anyhow!(other),
        },
        other => anyhow::anyhow!(other),
    }
}

pub fn send(service: &str, account: &str, peer: &str, text: &str) -> Result<()> {
    proxy()?
        .call::<_, _, ()>("Send", &(service, account, peer, text))
        .map_err(plain)
        .context("Not sent")
}

/// Kinds of account, as (protocol id, name).
pub fn protocols() -> Result<Vec<(String, String)>> {
    proxy()?.call("Protocols", &()).map_err(plain)
}

pub fn accounts() -> Result<Vec<Account>> {
    let found: Vec<(String, String, String)> = proxy()?.call("Accounts", &()).map_err(plain)?;
    Ok(found
        .into_iter()
        .map(|(protocol, user, state)| Account {
            protocol,
            user,
            state,
        })
        .collect())
}

pub fn add(protocol: &str, user: &str, password: &str) -> Result<()> {
    proxy()?
        .call("Add", &(protocol, user, password))
        .map_err(plain)
}

pub fn remove(protocol: &str, user: &str) -> Result<()> {
    proxy()?.call("Remove", &(protocol, user)).map_err(plain)
}
