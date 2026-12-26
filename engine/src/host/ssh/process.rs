//! Commands without a terminal on an SSH server. n2n-server runs through them.
use super::{READY, RUNTIME, Startup, check_alias, sh, start};
use crate::host::{Query, server::wait};
use bytes::{Buf, Bytes};
use russh::{ChannelMsg, ChannelWriteHalf, client};
use std::io::{self, Read, Write};
use std::sync::{Arc, mpsc::SendError};
use std::time::Instant;
use tokio::sync::{Notify, mpsc, watch};

/// The exit status once the command has ended, or `None` inside when it reported none.
type Ended = Option<Option<i32>>;

/// A command on the server. Dropping it closes the command's channel.
pub(in crate::host) struct Process {
    ended: watch::Receiver<Ended>,
    stop: Arc<Notify>,
}

impl Process {
    /// Run `script` with `/bin/sh` over the open connection to `alias`. This never logs in, so
    /// work in the background cannot ask the user anything after a connection is lost.
    pub fn spawn(
        query: &Query,
        deadline: Instant,
        alias: &str,
        script: &str,
    ) -> io::Result<(Self, Stdin, Stdout)> {
        check_alias(alias).map_err(io::Error::other)?;
        let alias = alias.to_owned();
        let script = format!("printf '\\033]7506;ready\\007'\n{script}");
        let (sender, started) = std::sync::mpsc::channel();
        RUNTIME.spawn(async move {
            let channel = start(&alias, None, sh(&script), false).await;
            // The caller has stopped waiting.
            if let Err(SendError(Ok(channel))) = sender.send(channel) {
                let _ = channel.close().await;
            }
        });
        let channel = wait(query, deadline, &started)?
            .unwrap_or_else(|| Err("no channel".into()))
            .map_err(io::Error::other)?;
        let (mut read, write) = channel.split();
        let write = Arc::new(write);
        let (sender, output) = mpsc::channel(super::OUTPUT_QUEUE);
        let (status, ended) = watch::channel(None);
        let stop = Arc::new(Notify::new());
        let (stopped, closing) = (stop.clone(), write.clone());
        RUNTIME.spawn(async move {
            let mut code = None;
            let reading = async {
                // The user's shell configuration may print something before the script starts.
                let mut startup = Startup::new();
                while let Some(message) = startup.wait(read.wait()).await {
                    match message {
                        ChannelMsg::Data { mut data } => {
                            if startup.deadline.is_some() {
                                match startup.push(&data) {
                                    Ok(Some(at)) => {
                                        data = startup.banner.split_off(at + READY.len()).into();
                                        startup.banner = Vec::new();
                                    }
                                    Ok(None) => continue,
                                    Err(()) => return,
                                }
                            }
                            // Output that nobody reads must not hold up the connection.
                            drop(sender.send(data).await);
                        }
                        ChannelMsg::ExitStatus { exit_status } => code = Some(exit_status as i32),
                        _ => {}
                    }
                }
            };
            tokio::select! {
                () = reading => {}
                () = stopped.notified() => {}
            }
            drop(sender);
            status.send_replace(Some(code));
            let _ = closing.close().await;
        });
        let input = Stdin {
            write,
            ended: ended.clone(),
        };
        let output = Stdout {
            output,
            rest: Bytes::new(),
        };
        Ok((Self { ended, stop }, input, output))
    }

    pub fn try_wait(&self) -> Ended {
        *self.ended.borrow()
    }

    pub fn kill(&self) {
        self.stop.notify_one();
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.kill();
    }
}

/// Dropping it ends the command's input.
pub(in crate::host) struct Stdin {
    write: Arc<ChannelWriteHalf<client::Msg>>,
    ended: watch::Receiver<Ended>,
}

impl Write for Stdin {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        RUNTIME.block_on(async {
            tokio::select! {
                sent = self.write.data_bytes(Bytes::copy_from_slice(bytes)) => {
                    sent.map_err(io::Error::other)
                }
                // Without a connection, room for more input never comes.
                _ = self.ended.wait_for(Option::is_some) => Err(io::ErrorKind::BrokenPipe.into()),
            }
        })?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Stdin {
    fn drop(&mut self) {
        let write = self.write.clone();
        RUNTIME.spawn(async move { write.eof().await });
    }
}

pub(in crate::host) struct Stdout {
    output: mpsc::Receiver<Bytes>,
    rest: Bytes,
}

impl Read for Stdout {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        while self.rest.is_empty() {
            match self.output.blocking_recv() {
                Some(data) => self.rest = data,
                None => return Ok(0),
            }
        }
        let length = buffer.len().min(self.rest.len());
        self.rest.copy_to_slice(&mut buffer[..length]);
        Ok(length)
    }
}
