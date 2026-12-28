//! A program in a terminal on this computer (not on a server): "Ask your AI" runs
//! the user's own AI program in one. Its threads end when the program does.

use crate::error::{Error, Result};
use crate::terminal::TermEvent;
use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

pub struct LocalPty {
    keys: mpsc::Sender<Vec<u8>>,
    /// Gone once the program has ended.
    master: Arc<Mutex<Option<Box<dyn MasterPty + Send>>>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
}

fn size(cols: u32, rows: u32) -> PtySize {
    let fit = |n: u32| n.clamp(1, 1000) as u16;
    PtySize {
        cols: fit(cols),
        rows: fit(rows),
        pixel_width: 0,
        pixel_height: 0,
    }
}

fn failed(what: &str, e: impl std::fmt::Display) -> Error {
    Error::InvalidInput(format!("{what}: {e}"))
}

impl LocalPty {
    /// Starts `program`. The returned receiver answers when it has ended.
    pub fn open<F>(
        program: &Path,
        args: &[String],
        env: &[(&str, String)],
        folder: &Path,
        (cols, rows): (u32, u32),
        sink: F,
    ) -> Result<(Self, tokio::sync::oneshot::Receiver<()>)>
    where
        F: Fn(TermEvent) + Send + Sync + 'static,
    {
        let pair = native_pty_system()
            .openpty(size(cols, rows))
            .map_err(|e| failed("this computer didn't give Orbital a terminal", e))?;
        let mut cmd = CommandBuilder::new(program);
        cmd.args(args);
        cmd.cwd(folder);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        for (k, v) in env {
            cmd.env(k, v);
        }
        let mut child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|e| failed(&format!("{} didn't start", program.display()), e))?;
        // Ours must be closed for the end of the program to show.
        drop(pair.slave);
        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| failed("the terminal can't be read", e))?;
        let mut writer = pair
            .master
            .take_writer()
            .map_err(|e| failed("the terminal can't be written to", e))?;
        let killer = Mutex::new(child.clone_killer());
        let master = Arc::new(Mutex::new(Some(pair.master)));

        let (keys, typed) = mpsc::channel::<Vec<u8>>();
        std::thread::spawn(move || {
            for d in typed {
                if writer.write_all(&d).and_then(|_| writer.flush()).is_err() {
                    break;
                }
            }
        });
        let sink = Arc::new(sink);
        let out = sink.clone();
        let (read_all, all_read) = mpsc::channel::<()>();
        std::thread::spawn(move || {
            let mut buf = [0u8; 16 * 1024];
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 {
                    break;
                }
                out(TermEvent::Data(buf[..n].to_vec()));
            }
            let _ = read_all.send(());
        });
        let (ended, done) = tokio::sync::oneshot::channel();
        let held = master.clone();
        std::thread::spawn(move || {
            let code = child.wait().ok().map(|s| s.exit_code());
            // Windows ends the output only when the terminal goes. A program left
            // behind can hold it open elsewhere, so its last words get a moment, not forever.
            let last = if cfg!(windows) {
                None
            } else {
                all_read.recv_timeout(Duration::from_millis(500)).ok()
            };
            held.lock().unwrap_or_else(|p| p.into_inner()).take();
            if last.is_none() {
                let _ = all_read.recv_timeout(Duration::from_millis(500));
            }
            sink(TermEvent::Exit(code));
            let _ = ended.send(());
        });
        Ok((Self { keys, master, killer }, done))
    }

    pub fn write(&self, data: &[u8]) {
        // It fails only when the program has ended.
        let _ = self.keys.send(data.to_vec());
    }

    pub fn resize(&self, cols: u32, rows: u32) {
        if let Some(m) = self.master.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
            let _ = m.resize(size(cols, rows));
        }
    }

    pub fn kill(&self) {
        let _ = self.killer.lock().unwrap_or_else(|p| p.into_inner()).kill();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn run(script: &str) -> (LocalPty, tokio::sync::oneshot::Receiver<()>, mpsc::Receiver<TermEvent>) {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let (p, done) = LocalPty::open(
            Path::new("/bin/sh"),
            &["-c".into(), script.into()],
            &[("ORBITAL_TEST", "from the environment".into())],
            Path::new("/"),
            (91, 33),
            move |e| drop(tx.lock().unwrap().send(e)),
        )
        .unwrap();
        (p, done, rx)
    }

    /// Everything printed until `want` shows, or the program ends.
    fn until(rx: &mpsc::Receiver<TermEvent>, want: &str) -> (String, Option<u32>) {
        let mut text = String::new();
        while let Ok(e) = rx.recv_timeout(Duration::from_secs(10)) {
            match e {
                TermEvent::Data(d) => text.push_str(&String::from_utf8_lossy(&d)),
                TermEvent::Exit(c) => return (text, c),
                TermEvent::Quiet(_) => {}
            }
            if !want.is_empty() && text.contains(want) {
                break;
            }
        }
        (text, None)
    }

    #[test]
    fn runs_a_program_with_its_size_variables_and_keys() {
        let (p, _done, rx) = run("stty size; echo \"$ORBITAL_TEST\"; read x; echo \"got $x\"; stty size; exit 7");
        let (text, _) = until(&rx, "environment");
        assert!(text.contains("33 91"), "{text}");
        p.resize(100, 40);
        p.write(b"hello\r");
        let (text, code) = until(&rx, "");
        assert!(text.contains("got hello") && text.contains("40 100"), "{text}");
        assert_eq!(code, Some(7));
    }

    #[test]
    fn closing_ends_the_program() {
        let (p, done, rx) = run("echo up; exec sleep 60");
        until(&rx, "up");
        let at = std::time::Instant::now();
        p.kill();
        done.blocking_recv().unwrap();
        assert!(at.elapsed() < Duration::from_secs(5));
        p.write(b"too late");
        p.resize(10, 10);
    }

    #[test]
    fn a_missing_program_says_so() {
        let r = LocalPty::open(Path::new("/no/such/program"), &[], &[], Path::new("/"), (80, 24), |_| {});
        assert!(r.is_err());
    }
}
