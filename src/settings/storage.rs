//! Serialize window and directory writes off the UI thread, including the final layout.
use std::{sync::mpsc, thread};

type Job = Box<dyn FnOnce() + Send>;

pub(crate) struct Storage {
    tx: Option<mpsc::Sender<Job>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Default for Storage {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel::<Job>();
        let worker = thread::Builder::new()
            .name("Window storage".into())
            .spawn(move || {
                for job in rx {
                    job();
                }
            })
            .ok();
        Self {
            tx: Some(tx),
            worker,
        }
    }
}

impl Storage {
    pub fn submit(&self, job: impl FnOnce() + Send + 'static) {
        if self.tx.as_ref().unwrap().send(Box::new(job)).is_err() {
            eprintln!("Window storage is unavailable");
        }
    }

    /// Wait for the submitted writes.
    pub fn flush(&self) {
        let (tx, rx) = mpsc::channel::<()>();
        // The sender goes away with the job, also when no worker can run it.
        self.submit(move || drop(tx));
        let _ = rx.recv();
    }
}

impl Drop for Storage {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[test]
fn blocked_writer_does_not_block_submissions_and_shutdown_drains_in_order() {
    let storage = Storage::default();
    let (release, wait) = mpsc::channel();
    let (tx, rx) = mpsc::channel();
    storage.submit(move || {
        wait.recv_timeout(std::time::Duration::from_secs(3))
            .unwrap()
    });
    for n in 0..4 {
        let tx = tx.clone();
        storage.submit(move || tx.send(n).unwrap());
    }
    assert!(rx.try_recv().is_err());
    release.send(()).unwrap();
    drop(storage);
    assert_eq!(rx.try_iter().collect::<Vec<_>>(), [0, 1, 2, 3]);
}
