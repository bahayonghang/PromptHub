//! One bounded v1 request per authenticated local stream. Only a lock owner
//! binds a server. A client selects this route once, before sending any input.
use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::runtime::Builder;
use tokio::sync::watch;
use tokio::task::JoinSet;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use super::{
    execute_on_desktop,
    protocol::{self, Action},
};
use crate::error::{AppError, CommandResult};
use crate::ownership::RootIdentity;
use crate::services::agent_tags::WriteReceipt;
use crate::state::AppState;

#[cfg(unix)]
#[path = "unix.rs"]
mod platform;
#[cfg(windows)]
#[path = "windows.rs"]
mod platform;

// Legacy PHLP peers know only the protocol number and cannot verify a release.
const MAGIC: &[u8; 4] = b"PHL2";
const RELEASE: &[u8] = crate::identity::VERSION.as_bytes();
const MAX_FRAME: usize = 16 * 1024 * 1024;
const MAX_CLIENTS: usize = 8;
const HANDSHAKE: Duration = Duration::from_secs(3);
const TRANSFER: Duration = Duration::from_secs(45);

fn unavailable() -> AppError {
    AppError::capability_unavailable("The desktop owns this library and could not be reached.")
        .with_details(json!({"reason":"desktopUnavailable"}))
}

fn lost_receipt(mutation: bool) -> AppError {
    if mutation {
        AppError::io("The write outcome is unknown. Search the library and read matching records before attempting another write.")
            .with_details(json!({"reason":"outcomeUnknown"}))
    } else {
        AppError::io("The desktop read was interrupted. Retry the read.")
    }
}

async fn send_hello(stream: &mut (impl AsyncWrite + Unpin)) -> io::Result<()> {
    let mut hello = Vec::with_capacity(14 + RELEASE.len());
    hello.extend_from_slice(MAGIC);
    hello.extend_from_slice(&protocol::VERSION.to_be_bytes());
    hello.extend_from_slice(&(RELEASE.len() as u16).to_be_bytes());
    hello.extend_from_slice(RELEASE);
    stream.write_all(&hello).await?;
    stream.flush().await
}

async fn compatible_hello(stream: &mut (impl AsyncRead + Unpin)) -> io::Result<bool> {
    let mut magic = [0; 4];
    stream.read_exact(&mut magic).await?;
    let version = stream.read_u64().await?;
    if &magic != MAGIC
        || version != protocol::VERSION
        || stream.read_u16().await? as usize != RELEASE.len()
    {
        return Ok(false);
    }
    let mut release = [0; RELEASE.len()];
    stream.read_exact(&mut release).await?;
    Ok(release == RELEASE)
}

async fn read_frame(stream: &mut (impl AsyncRead + Unpin)) -> io::Result<Vec<u8>> {
    let len = stream.read_u32().await? as usize;
    if len > MAX_FRAME {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    let mut bytes = vec![0; len];
    stream.read_exact(&mut bytes).await?;
    Ok(bytes)
}

async fn write_frame(stream: &mut (impl AsyncWrite + Unpin), bytes: &[u8]) -> io::Result<()> {
    stream.write_u32(bytes.len() as u32).await?;
    stream.write_all(bytes).await?;
    stream.flush().await
}

#[derive(Serialize)]
struct Request<'a> {
    #[serde(rename = "protocolVersion")]
    version: u64,
    #[serde(flatten)]
    action: &'a Action,
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Reply {
    Success { ok: bool, data: Value },
    Failure { ok: bool, error: AppError },
}

fn checked_data(action: &Action, data: Value) -> Result<Value, AppError> {
    let target = match action {
        Action::TagsAdd { id, .. }
        | Action::TagsSet { id, .. }
        | Action::ClassificationAdd { id, .. }
        | Action::ClassificationSet { id, .. } => Some(id),
        Action::Create { .. } => None,
        _ => return Ok(data),
    };
    let receipt: WriteReceipt = serde_json::from_value(data).map_err(|_| lost_receipt(true))?;
    if receipt.id.trim().is_empty()
        || receipt.current_version < 1
        || target.is_some_and(|id| *id != receipt.id)
    {
        return Err(lost_receipt(true));
    }
    Ok(json!(receipt))
}

pub(super) fn forward(root: &RootIdentity, action: Action) -> Result<Value, AppError> {
    let runtime = Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| unavailable())?;
    runtime.block_on(exchange(root, action))
}

async fn exchange(root: &RootIdentity, action: Action) -> Result<Value, AppError> {
    let bytes = serde_json::to_vec(&Request {
        version: protocol::VERSION,
        action: &action,
    })
    .map_err(|_| AppError::validation("Could not encode the helper action."))?;
    if bytes.len() > MAX_FRAME {
        return Err(AppError::validation(
            "The desktop request exceeds the local IPC frame limit.",
        ));
    }
    let mut stream = timeout(HANDSHAKE, async {
        let mut stream = platform::connect(root).await.map_err(|_| unavailable())?;
        if !compatible_hello(&mut stream)
            .await
            .map_err(|_| unavailable())?
        {
            return Err(protocol::version_mismatch());
        }
        send_hello(&mut stream).await.map_err(|_| unavailable())?;
        if stream.read_u8().await.map_err(|_| unavailable())? != 1 {
            return Err(protocol::version_mismatch());
        }
        Ok(stream)
    })
    .await
    .map_err(|_| unavailable())??;

    // A header alone cannot dispatch anything. Once the body starts, assume
    // a complete request may have reached the owner and never send it again.
    timeout(HANDSHAKE, stream.write_u32(bytes.len() as u32))
        .await
        .map_err(|_| unavailable())?
        .map_err(|_| unavailable())?;
    let lost = || lost_receipt(action.is_mutation());
    let reply = timeout(TRANSFER, async {
        stream.write_all(&bytes).await?;
        stream.flush().await?;
        read_frame(&mut stream).await
    })
    .await
    .map_err(|_| lost())?
    .map_err(|_| lost())?;
    match serde_json::from_slice(&reply).map_err(|_| lost())? {
        Reply::Success { ok: true, data } if !data.is_null() => checked_data(&action, data),
        Reply::Failure { ok: false, error } => Err(error),
        _ => Err(lost()),
    }
}

async fn handle(
    mut stream: impl AsyncRead + AsyncWrite + Unpin,
    host: Arc<impl AsRef<AppState> + Send + Sync + 'static>,
) -> io::Result<()> {
    let admitted = timeout(HANDSHAKE, async {
        send_hello(&mut stream).await?;
        let compatible = compatible_hello(&mut stream).await?;
        stream.write_u8(u8::from(compatible)).await?;
        stream.flush().await?;
        Ok::<_, io::Error>(compatible)
    })
    .await??;
    if !admitted {
        return Ok(());
    }
    let bytes = timeout(TRANSFER, read_frame(&mut stream)).await??;
    let request = protocol::read(bytes.as_slice());
    let mutation = request.as_ref().is_ok_and(|action| action.is_mutation());
    let result = match request {
        Ok(action) => {
            tokio::task::spawn_blocking(move || execute_on_desktop((*host).as_ref(), action))
                .await?
        }
        Err(error) => Err(error),
    };
    let committed = result.is_ok() && mutation;
    let mut reply = serde_json::to_vec(&CommandResult::from(result))?;
    if reply.len() > MAX_FRAME {
        if committed {
            return Err(io::Error::from(io::ErrorKind::InvalidData));
        }
        // A large read is a known failure and the client may narrow its search.
        reply = serde_json::to_vec(&CommandResult::<Value>::Err(AppError::io(
            "The desktop response exceeds the local IPC frame limit.",
        )))?;
    }
    timeout(TRANSFER, write_frame(&mut stream, &reply)).await?
}

async fn serve(
    listener: &mut platform::Listener,
    stop: &CancellationToken,
    host: &Arc<impl AsRef<AppState> + Send + Sync + 'static>,
) {
    let mut clients = JoinSet::new();
    loop {
        tokio::select! {
            biased;
            _ = stop.cancelled() => break,
            Some(_) = clients.join_next(), if !clients.is_empty() => {}
            stream = listener.accept(), if clients.len() < MAX_CLIENTS => {
                match stream {
                    Ok(stream) => { clients.spawn(handle(stream, Arc::clone(host))); }
                    Err(_) => tokio::time::sleep(Duration::from_millis(25)).await,
                }
            }
        }
    }
}

// A distinct authenticated address, not a seventh helper action. Keep the
// address short enough for Unix-domain sockets even with a ten-digit UID.
fn activation_address(root: &RootIdentity) -> RootIdentity {
    RootIdentity {
        user: root.user.clone(),
        id: format!("activate.{}", &root.id[..48]),
    }
}

pub(crate) fn activate(base: &std::path::Path) -> Result<(), AppError> {
    let address = activation_address(&RootIdentity::resolve(base)?);
    let runtime = Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| unavailable())?;
    runtime.block_on(async {
        timeout(HANDSHAKE, async {
            // A simultaneous winner can still be starting the renderer. Only
            // wait for a listener; never reconnect after sending the signal.
            let mut stream = loop {
                match platform::connect(&address).await {
                    Err(e)
                        if matches!(
                            e.kind(),
                            io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                        ) =>
                    {
                        tokio::time::sleep(Duration::from_millis(25)).await;
                    }
                    other => break other?,
                }
            };
            stream.write_all(b"PHA1").await?;
            stream.flush().await?;
            if stream.read_u8().await? != 1 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            Ok::<_, io::Error>(())
        })
        .await
        .map_err(|_| unavailable())?
        .map_err(|_| unavailable())
    })
}

async fn serve_activation(mut listener: platform::Listener, events: watch::Sender<()>) {
    loop {
        let Ok(mut stream) = listener.accept().await else {
            tokio::time::sleep(Duration::from_millis(25)).await;
            continue;
        };
        let _ = timeout(HANDSHAKE, async {
            let mut signal = [0u8; 4];
            stream.read_exact(&mut signal).await?;
            if &signal == b"PHA1" {
                events.send_replace(());
                stream.write_u8(1).await?;
                stream.flush().await?;
            }
            Ok::<_, io::Error>(())
        })
        .await;
    }
}

/// Owns the listener until shutdown. In-flight blocking database operations
/// retain their AppState (and OS ownership) until their handles have closed.
pub struct DesktopEndpoint {
    stop: CancellationToken,
    activations: watch::Receiver<()>,
    worker: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl DesktopEndpoint {
    pub fn start(host: impl AsRef<AppState> + Send + Sync + 'static) -> io::Result<Self> {
        let owner = host
            .as_ref()
            .root_owner()
            .ok_or(io::ErrorKind::PermissionDenied)?;
        let runtime = Builder::new_current_thread().enable_all().build()?;
        let (mut listener, activation) = {
            let _entered = runtime.enter();
            (
                platform::Listener::bind(&owner.identity)?,
                platform::Listener::bind(&activation_address(&owner.identity))?,
            )
        };
        let (events, activations) = watch::channel(());
        let stop = CancellationToken::new();
        let cancelled = stop.clone();
        let worker = std::thread::Builder::new()
            .name("prompthub-local-helper".into())
            .spawn(move || {
                let host = Arc::new(host);
                runtime.block_on(async {
                    tokio::select! {
                        _ = serve(&mut listener, &cancelled, &host) => {}
                        _ = serve_activation(activation, events) => {}
                    }
                });
                drop(listener);
                drop(runtime);
            })?;
        Ok(Self {
            stop,
            activations,
            worker: Mutex::new(Some(worker)),
        })
    }

    pub fn activations(&self) -> watch::Receiver<()> {
        self.activations.clone()
    }

    /// Stop admitting requests and join the listener before the host releases ownership.
    pub fn shutdown(&self) {
        self.stop.cancel();
        if let Some(worker) = self.worker.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = worker.join();
        }
    }
}

impl Drop for DesktopEndpoint {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests;
