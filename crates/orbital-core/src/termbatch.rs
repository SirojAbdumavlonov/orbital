//! Joins a terminal's output into fewer messages for the window. A server sends
//! fast output (a build log, `cat` of a big file) as thousands of small packets;
//! handing each to the window on its own keeps it busy unpacking messages
//! instead of drawing. The first output after a pause goes out at once, so
//! typing is never delayed; what follows within a few milliseconds goes together.

use crate::terminal::TermEvent;
use std::time::Duration;
use tokio::sync::mpsc;

/// Well under a frame at 120 Hz.
const GAP: Duration = Duration::from_millis(5);
/// One message is never larger than this.
const MOST: usize = 256 * 1024;

/// A sink that batches into `sink`. Everything arrives, in order, and an exit after all output.
pub fn batched<F>(sink: F) -> impl Fn(TermEvent) + Send + Sync + 'static
where
    F: Fn(TermEvent) + Send + Sync + 'static,
{
    let (tx, mut rx) = mpsc::unbounded_channel::<TermEvent>();
    tokio::spawn(async move {
        while let Some(first) = rx.recv().await {
            let mut next = Some(first);
            while let Some(ev) = next.take() {
                match ev {
                    TermEvent::Data(mut buf) => {
                        while buf.len() < MOST {
                            match rx.try_recv() {
                                Ok(TermEvent::Data(more)) => buf.extend_from_slice(&more),
                                Ok(other) => {
                                    next = Some(other);
                                    break;
                                }
                                Err(_) => break,
                            }
                        }
                        sink(TermEvent::Data(buf));
                    }
                    other => sink(other),
                }
            }
            tokio::time::sleep(GAP).await;
        }
    });
    move |ev| {
        let _ = tx.send(ev);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[tokio::test]
    async fn output_arrives_whole_in_order_and_in_few_messages() {
        let got: Arc<Mutex<Vec<Option<Vec<u8>>>>> = Default::default();
        let g = got.clone();
        let sink = batched(move |ev| {
            g.lock().unwrap().push(match ev {
                TermEvent::Data(d) => Some(d),
                TermEvent::Exit(_) | TermEvent::Quiet(_) => None,
            })
        });
        let mut sent = Vec::new();
        for i in 0..5000u32 {
            let part = format!("line {i}\r\n").into_bytes();
            sent.extend_from_slice(&part);
            sink(TermEvent::Data(part));
        }
        sink(TermEvent::Exit(Some(0)));
        for _ in 0..200 {
            if got.lock().unwrap().last().is_some_and(|x| x.is_none()) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let got = got.lock().unwrap();
        assert!(got.last().unwrap().is_none(), "the exit comes last");
        assert!(got.len() < 50, "{} messages", got.len());
        let all: Vec<u8> = got.iter().flatten().flatten().copied().collect();
        assert_eq!(all, sent);
    }

    #[tokio::test]
    async fn output_after_a_pause_is_not_held_back() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let sink = batched(move |ev| {
            if let TermEvent::Data(d) = ev {
                let _ = tx.send(d);
            }
        });
        sink(TermEvent::Data(b"a".to_vec()));
        let first = tokio::time::timeout(Duration::from_millis(500), rx.recv()).await.unwrap();
        assert_eq!(first.unwrap(), b"a");
    }
}
