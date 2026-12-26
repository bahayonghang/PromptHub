use super::{Failure, Result, Source, Updater};

impl Updater {
    /// Only fixed channel names and verified hex digests reach the transport.
    pub(super) fn fetch(
        &self,
        name: &str,
        mut remaining: u64,
        mut sink: impl FnMut(&[u8]) -> Result<()>,
    ) -> Result<()> {
        let mut receive = |chunk: &[u8]| {
            remaining = remaining
                .checked_sub(chunk.len() as u64)
                .ok_or(Failure::Integrity)?;
            sink(chunk)
        };
        match &self.source {
            #[cfg(any(feature = "update-fixture", test))]
            Source::Fixture => {
                use std::io::Read;
                let mut file = std::fs::File::open(self.root.join("feed").join(name))
                    .map_err(|_| Failure::Transport)?;
                let mut buffer = [0; 65536];
                loop {
                    let n = file.read(&mut buffer).map_err(|_| Failure::Transport)?;
                    if n == 0 {
                        return Ok(());
                    }
                    receive(&buffer[..n])?;
                }
            }
            #[cfg(not(feature = "update-fixture"))]
            Source::Https(base) => {
                use prompthub_core::services::{
                    network_safety::prepare_public_url, updater::CHECK_TIMEOUT,
                };
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()?
                    .block_on(async {
                        let (url, client) =
                            prepare_public_url(&format!("{base}/{name}"), CHECK_TIMEOUT, false)
                                .await
                                .map_err(|e| {
                                    if e.code_str() == "SSRF_BLOCKED" {
                                        Failure::Blocked
                                    } else {
                                        Failure::Transport
                                    }
                                })?;
                        let mut response = client
                            .get(url)
                            .send()
                            .await
                            .map_err(|_| Failure::Transport)?;
                        // The shared pinned client disables redirects. Reject even same-origin hops.
                        if response.status().is_redirection() {
                            return Err(Failure::Blocked);
                        }
                        if response.status() != reqwest::StatusCode::OK {
                            return Err(Failure::Transport);
                        }
                        while let Some(chunk) =
                            response.chunk().await.map_err(|_| Failure::Transport)?
                        {
                            receive(&chunk)?;
                        }
                        Ok(())
                    })
            }
        }
    }
}
