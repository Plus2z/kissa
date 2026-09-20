//! Portable PTY integration with process group signal management matching Section IV.1.

use nix::sys::signal::{kill, killpg, Signal};
use nix::unistd::Pid;
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

pub struct PtySession {
    master: Arc<Mutex<Box<dyn MasterPty + Send>>>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    child: Arc<Mutex<Box<dyn Child + Send + Sync>>>,
    pid: Option<u32>,
    killed: Arc<AtomicBool>,
    exited: Arc<AtomicBool>,
    size: Arc<RwLock<(u16, u16)>>,
}

impl PtySession {
    #[allow(clippy::too_many_arguments)]
    pub fn spawn(
        file: &str,
        args: &[String],
        cwd: &str,
        env: &[(&str, &str)],
        cols: u16,
        rows: u16,
        on_data: impl Fn(Vec<u8>) + Send + Sync + 'static,
        on_exit: impl Fn(Option<i32>) + Send + Sync + 'static,
    ) -> Result<Self, anyhow::Error> {
        let pty_system = native_pty_system();
        let pair = pty_system.openpty(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })?;

        let mut cmd = CommandBuilder::new(file);
        for a in args {
            cmd.arg(a);
        }
        cmd.cwd(cwd);
        for (k, v) in env {
            cmd.env(k, v);
        }

        let child = pair.slave.spawn_command(cmd)?;
        let pid = child.process_id();

        let reader = pair.master.try_clone_reader()?;
        let writer = pair.master.take_writer()?;

        let master = Arc::new(Mutex::new(pair.master));
        let writer = Arc::new(Mutex::new(writer));
        let child = Arc::new(Mutex::new(child));
        let killed = Arc::new(AtomicBool::new(false));
        let exited = Arc::new(AtomicBool::new(false));
        let size = Arc::new(RwLock::new((cols, rows)));

        let killed_reader = Arc::clone(&killed);
        let exited_reader = Arc::clone(&exited);
        let child_clone = Arc::clone(&child);

        // Reader thread: reads raw bytes from master PTY
        std::thread::Builder::new()
            .name("kissa-pty-reader".into())
            .spawn(move || {
                let mut reader = reader;
                let mut buf = [0u8; 8192];
                loop {
                    if killed_reader.load(Ordering::SeqCst) {
                        break;
                    }
                    match reader.read(&mut buf) {
                        Ok(0) => break, // EOF
                        Ok(n) => {
                            on_data(buf[..n].to_vec());
                        }
                        Err(_) => break,
                    }
                }

                // Child process exit waiting
                let exit_code = if let Ok(mut c) = child_clone.lock() {
                    c.wait().ok().map(|status| status.exit_code() as i32)
                } else {
                    None
                };
                exited_reader.store(true, Ordering::SeqCst);

                on_exit(exit_code);
            })?;

        Ok(Self {
            master,
            writer,
            child,
            pid,
            killed,
            exited,
            size,
        })
    }

    pub fn write(&self, data: &[u8]) -> Result<(), anyhow::Error> {
        if self.killed.load(Ordering::SeqCst) {
            return Ok(());
        }
        let mut w = self.writer.lock().map_err(|_| anyhow::anyhow!("Writer lock poisoned"))?;
        w.write_all(data)?;
        w.flush()?;
        Ok(())
    }

    pub fn resize(&self, cols: u16, rows: u16) -> Result<(), anyhow::Error> {
        if self.killed.load(Ordering::SeqCst) {
            return Ok(());
        }
        let master = self.master.lock().map_err(|_| anyhow::anyhow!("Master lock poisoned"))?;
        master.resize(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })?;
        *self.size.write().unwrap() = (cols, rows);
        Ok(())
    }

    pub fn get_size(&self) -> (u16, u16) {
        *self.size.read().unwrap()
    }

    pub fn kill(&self) {
        if self.killed.swap(true, Ordering::SeqCst) {
            return;
        }

        if self.exited.load(Ordering::SeqCst) {
            return;
        }

        if let Some(pid) = self.pid {
            let p = Pid::from_raw(pid as i32);

            let is_alive = if let Ok(mut c) = self.child.try_lock() {
                match c.try_wait() {
                    Ok(Some(_)) => {
                        self.exited.store(true, Ordering::SeqCst);
                        false
                    }
                    Ok(None) => true,
                    Err(_) => false,
                }
            } else {
                // If reader thread holds child lock, it is calling c.wait(), so process is already terminating/dead
                false
            };

            if !is_alive {
                return;
            }

            // Try process group SIGTERM, then single PID SIGTERM
            let _ = killpg(p, Signal::SIGTERM);
            let _ = kill(p, Signal::SIGTERM);

            let exited = Arc::clone(&self.exited);
            let child = Arc::clone(&self.child);

            // Background fallback SIGKILL after 1500ms only if process has not yet exited
            let check_and_kill = move || {
                if exited.load(Ordering::SeqCst) {
                    return;
                }
                if let Ok(mut c) = child.try_lock() {
                    if !exited.load(Ordering::SeqCst) {
                        if let Ok(None) = c.try_wait() {
                            let _ = killpg(p, Signal::SIGKILL);
                            let _ = kill(p, Signal::SIGKILL);
                            let _ = c.kill();
                        } else {
                            exited.store(true, Ordering::SeqCst);
                        }
                    }
                }
            };

            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                handle.spawn(async move {
                    tokio::time::sleep(Duration::from_millis(1500)).await;
                    check_and_kill();
                });
            } else {
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(1500));
                    check_and_kill();
                });
            }
        }
    }
}

impl Drop for PtySession {
    fn drop(&mut self) {
        self.kill();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    #[tokio::test]
    async fn test_pty_spawn_and_write() {
        let output = Arc::new(Mutex::new(Vec::new()));
        let out_clone = Arc::clone(&output);

        let pty = PtySession::spawn(
            "/bin/bash",
            &["-c".into(), "echo 'pty-hello'".into()],
            "/tmp",
            &[("TERM", "xterm-256color")],
            80,
            24,
            move |data| {
                out_clone.lock().unwrap().extend_from_slice(&data);
            },
            |_code| {},
        )
        .expect("Spawn PTY");

        tokio::time::sleep(Duration::from_millis(200)).await;
        let received = String::from_utf8_lossy(&output.lock().unwrap()).to_string();
        assert!(received.contains("pty-hello"));
        pty.kill();
    }
}
