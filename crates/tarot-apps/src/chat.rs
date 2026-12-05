//! Chat accounts, which the phone service holds through libpurple.
use anyhow::{Context, Result};
use zbus::blocking::{Connection, Proxy};

const NAME: &str = "org.tarot.PhoneService";
const PATH: &str = "/org/tarot/Chat";
const INTERFACE: &str = "org.tarot.Chat";

fn proxy() -> Result<Proxy<'static>> {
    let bus = Connection::session()?;
    Ok(Proxy::new(&bus, NAME, PATH, INTERFACE)?)
}

pub fn send(service: &str, account: &str, peer: &str, text: &str) -> Result<()> {
    proxy()?
        .call::<_, _, ()>("Send", &(service, account, peer, text))
        .context("The chat service did not take it")?;
    Ok(())
}
