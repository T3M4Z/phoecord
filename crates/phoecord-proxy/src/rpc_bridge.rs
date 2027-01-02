//! RichPresenceBridge on a proxy launch: this process runs the plugin chain, so it takes the local
//! RPC endpoint apps look for and relays them to the client
//! ([`phoecord_loader::rpc_endpoint`], [`phoecord_plugins::rich_presence_bridge`]).

use crate::Proxy;
use phoecord_loader::rpc_endpoint::{self, RpcConn};
use phoecord_plugins::rich_presence_bridge::{self, Conn, PLUGIN_ID};
use std::io;
use std::sync::Arc;

/// One app's or the client's connection, as the relay reads it.
struct Pipe(RpcConn);

impl Conn for Pipe {
    fn read_now(&mut self, buf: &mut [u8]) -> io::Result<Option<usize>> {
        self.0.read_now(buf)
    }
    fn write_all(&mut self, data: &[u8]) -> io::Result<()> {
        self.0.write_all(data)
    }
}

/// Takes the endpoint once the plugin runs. Once, before the clients start, so that apps find
/// PhoeCord first.
pub fn lend(proxy: &Arc<Proxy>) {
    let proxy = Arc::downgrade(proxy);
    let wanted = Arc::new(move || proxy.upgrade().is_some_and(|p| p.runs(PLUGIN_ID)));
    let asks = wanted.clone();
    rpc_endpoint::spawn(
        move || asks(),
        move |app| {
            rich_presence_bridge::serve(
                Pipe(app),
                || rpc_endpoint::client_endpoint(0).map(Pipe),
                &*wanted,
            );
        },
        |line| tracing::info!("{line}"),
    );
}
