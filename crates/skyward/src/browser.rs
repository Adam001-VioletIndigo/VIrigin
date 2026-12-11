//! Reading a page of the web into words the screen can show: on a thread of
//! its own, which tells the screen once the page has come, and is let go
//! once it has.

use anyhow::{Context, Result};
use skyward_net::http::{self, Servers};
use skyward_net::page::{self, Page};
use std::io::Read;
use std::os::fd::RawFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// The most of a page that is read: what lies past it is left unread.
const MAX_BYTES: u64 = 4 << 20;

/// How the browser's requests introduce themselves, as a browser's do.
const UA: &str = "Mozilla/5.0 (Linux; Android 16) AppleWebKit/537.36 (KHTML, like Gecko) Skyward/0.5.1 Chrome/140.0.0.0 Mobile Safari/537.36";

pub enum Task {
    /// Read the page at `url`, from the network joined.
    Fetch { url: String },
}

pub enum Event {
    /// The page at the address asked for, as words the screen can show; or
    /// why it did not come.
    Fetched(Result<Page, String>),
}

pub struct Worker {
    stop: Arc<AtomicBool>,
    /// The connection in use, which stopping cuts at once.
    agent: Arc<Mutex<Option<ureq::Agent>>>,
    /// The screen lets it go once the work has ended, or once it has been
    /// told to stop.
    worker: skyward_sys::worker::Worker<Event>,
}

impl Worker {
    pub fn start(task: Task, servers: Servers) -> Result<Worker> {
        let stop = Arc::new(AtomicBool::new(false));
        let agent: Arc<Mutex<Option<ureq::Agent>>> = Arc::new(Mutex::new(None));
        let (stopping, using) = (stop.clone(), agent.clone());
        let worker = skyward_sys::worker::Worker::start("browser", move |teller| {
            let Task::Fetch { url } = task;
            let a = http::agent(servers);
            *using.lock().expect("the agent is not held by a thread that panicked") = Some(a.clone());
            teller.tell(Event::Fetched(read(&a, &url, &stopping)));
        })?;
        Ok(Worker { stop, agent, worker })
    }

    /// Readable while events wait.
    pub fn fd(&self) -> RawFd {
        self.worker.fd()
    }

    /// The events since the last call.
    pub fn events(&self) -> Vec<Event> {
        self.worker.events()
    }

    /// Stop at once, cutting the connection in use.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(a) = self.agent.lock().expect("the agent is not held by a thread that panicked").take() {
            a.shutdown();
        }
    }
}

/// The page at `url` as words.
fn read(agent: &ureq::Agent, url: &str, stop: &AtomicBool) -> Result<Page, String> {
    let read = || -> Result<Page> {
        // A server may refuse a request that does not look like a browser's:
        // the library's own name in User-Agent is answered 403 by several
        // sites, so the request introduces itself as a browser, and asks for
        // the HTML it can show. ponytail: text pages only; a page served as
        // GBK still reads as mojibake until a decoder is carried.
        let mut response = agent
            .get(url)
            .header("User-Agent", UA)
            .header("Accept", "text/html,application/xhtml+xml,text/plain;q=0.9,*/*;q=0.8")
            .header("Accept-Language", "zh-CN,zh;q=0.9,en;q=0.8")
            .call()
            .with_context(|| format!("ask for {url}"))?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            anyhow::bail!("the server answered {status} for {url}");
        }
        // Where the server says the page is longer than is read, what has
        // come by then is shown and the rest is left unread.
        let mut body = response.body_mut().with_config().limit(MAX_BYTES).reader();
        let mut bytes = Vec::new();
        let mut buf = vec![0u8; 16 << 10];
        loop {
            if stop.load(Ordering::Relaxed) {
                anyhow::bail!(skyward_net::Stopped);
            }
            match body.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => bytes.extend_from_slice(&buf[..n]),
                Err(e) if bytes.len() as u64 >= MAX_BYTES => {
                    let _ = e;
                    break;
                }
                Err(e) => return Err(e).context("read the page"),
            }
        }
        Ok(page::parse(url, &String::from_utf8_lossy(&bytes)))
    };
    read().map_err(|e| {
        let _ = skyward_sys::kmsg(&format!("reading {url}: {e:#}"));
        format!("{e:#}")
    })
}
