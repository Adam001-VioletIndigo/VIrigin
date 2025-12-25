//! The browser page: the address it is at, the page read from it as words
//! the screen can show, and the links on the page that lead elsewhere.

use super::*;

/// How reading the address the browser page shows stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Reading {
    #[default]
    Idle,
    /// The address is being read.
    Reading,
    /// It could not be read, and why.
    Failed(String),
}

/// The browser page as it stands: the address in its field, the page read
/// from it, and the addresses read before it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Browser {
    /// The address the page is at, or the one typed and not read yet.
    pub address: String,
    /// The page read from that address, once one has come.
    pub page: Option<Page>,
    pub stage: Reading,
    /// The addresses the page was at before this one, newest last, which the
    /// back row returns to.
    pub history: Vec<String>,
}

impl Browser {
    /// Reads the address asked next, keeping the address the page is at for
    /// the back row. Returns the address as it is read: one typed without
    /// what leads it is read over https.
    pub fn go(&mut self, asked: &str) -> String {
        let url = addressed(asked);
        if !self.address.is_empty() && self.address != url {
            self.history.push(std::mem::take(&mut self.address));
        }
        self.address = url.clone();
        self.stage = Reading::Reading;
        url
    }

    /// The address read before this one, which the page goes back to.
    pub fn ungo(&mut self) -> Option<String> {
        let url = self.history.pop()?;
        self.address = url.clone();
        self.stage = Reading::Reading;
        Some(url)
    }

    /// The links on the page read, by their place on it.
    pub fn places(&self) -> Vec<Link> {
        self.page.as_ref().map(|p| p.places()).unwrap_or_default()
    }
}

/// The address asked as the browser reads it: a name typed without what
/// leads an address read as if it were https, and the rest as it stands.
fn addressed(asked: &str) -> String {
    let asked = asked.trim();
    if asked.contains("://") { asked.to_string() } else { format!("https://{asked}") }
}

impl App {
    /// The page read from the address the browser page shows, as it came, or
    /// why it did not.
    pub fn page_read(&mut self, outcome: Result<Page, String>) {
        let b = &mut self.state.browser;
        match outcome {
            Ok(page) => {
                b.address = page.url.clone();
                b.page = Some(page);
                b.stage = Reading::Idle;
            }
            Err(why) => b.stage = Reading::Failed(why),
        }
        if matches!(self.screen(), Screen::Browser | Screen::BrowserAddress) {
            self.refresh();
        }
    }
}
