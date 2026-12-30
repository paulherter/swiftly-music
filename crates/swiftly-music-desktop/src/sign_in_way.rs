//! The way through the sign-in: which page stands. The core's step decides it; only what the core does not know (a tile
//! was chosen, "Andere Person") is kept here (`SignInScreen.swift`).

use swiftly_music_vm::{MusicService, SignInStep, SignInView};

/// A page of the sign-in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    /// A known server was asked by itself and has not answered yet.
    Waiting,
    /// "Welchen Server hast du?".
    Services,
    /// Its address.
    Address,
    /// The address leads to another name.
    Moved,
    /// "Wer hört?".
    People,
    /// Name and password.
    Name,
    /// The password of the person that was chosen.
    Password,
    /// The Quick Connect code.
    Code,
}

/// Where the way back leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Back {
    /// Out of the sign-in.
    Leave,
    /// A page before this one that only the window knows.
    Here,
    /// The core goes back to the address.
    ChangeAddress,
    /// What runs is stopped; the address stands as it was typed.
    Stop,
    /// From the code to name and password.
    CancelCode,
    /// Lets go of the person that was chosen.
    LetGo(String),
}

/// What the fields do when the core has gone on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fields {
    /// The address field takes this.
    pub address: Option<String>,
    /// The name field takes this.
    pub name: Option<String>,
    /// The password goes.
    pub no_password: bool,
    /// The server is there now: the password that was sent before goes out.
    pub send: bool,
}

/// The card on Start about a sign-in that has run out. Closed, it stays away until one runs out again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExpiredCard {
    closed: bool,
}

impl ExpiredCard {
    /// Whether it stands; `expired`: the server refuses the stored sign-in.
    pub fn shows(&mut self, expired: bool) -> bool {
        self.closed &= expired;
        expired && !self.closed
    }

    /// Its cross.
    pub fn close(&mut self) {
        self.closed = true;
    }
}

/// What the window remembers of the way.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Way {
    /// The first page is left.
    typing: bool,
    /// The tile that was chosen.
    picked: Option<MusicService>,
    /// "Andere Person": the name is typed although the server lists people.
    other: bool,
    /// The server is known: only its people are asked for.
    known: bool,
    /// The person is known too: only the password is asked for.
    again: bool,
    /// The password was sent and waits for the server's answer to the address.
    waits: bool,
    /// That server has said something.
    answered: bool,
    step: Option<SignInStep>,
    chosen: Option<String>,
}

impl Way {
    /// The way for another person on a server that is known.
    pub fn to_known_server() -> Self {
        Self {
            known: true,
            typing: true,
            ..Self::default()
        }
    }

    /// The way for a person whose sign-in the server no longer takes.
    pub fn once_more() -> Self {
        Self {
            again: true,
            ..Self::to_known_server()
        }
    }

    /// Whether the person is known.
    pub fn is_again(&self) -> bool {
        self.again
    }

    /// "Anmelden" was pressed while the core stands at `step`.
    pub fn press(&mut self, step: SignInStep) {
        self.waits = self.again && matches!(step, SignInStep::Address | SignInStep::Detecting);
    }

    /// Whether a page that signs in works on what was asked for. Asking a known server in the background is not that.
    pub fn is_busy(&self, view: &SignInView) -> bool {
        if self.again {
            self.waits || view.step == SignInStep::SigningIn
        } else {
            view.busy
        }
    }

    /// The service whose mark stands over the page.
    pub fn service(&self, view: &SignInView) -> Option<MusicService> {
        view.service.or(self.picked)
    }

    /// Whether the server is known.
    pub fn is_known(&self) -> bool {
        self.known
    }

    /// The page for what the core shows; `name` is what the name field holds.
    pub fn page(&self, view: &SignInView, name: &str) -> Page {
        match view.step {
            SignInStep::QuickConnect => Page::Code,
            SignInStep::Moved => Page::Moved,
            // Who and where are known: the password can be typed while the server is asked, and when it does not answer.
            _ if self.again => Page::Password,
            SignInStep::Address | SignInStep::Detecting => {
                if self.known && !self.answered && view.error.is_none() {
                    Page::Waiting
                } else if self.typing {
                    Page::Address
                } else {
                    Page::Services
                }
            }
            _ if view.people.is_empty() || self.other => Page::Name,
            _ if view.chosen_name.is_some() => Page::Password,
            // Someone who already types a name keeps the field when the people arrive late.
            _ if name.is_empty() => Page::People,
            _ => Page::Name,
        }
    }

    /// The first page is done: with a tile, or straight to the address.
    pub fn pick(&mut self, service: Option<MusicService>) {
        self.picked = service;
        self.typing = true;
    }

    /// "Andere Person".
    pub fn someone_else(&mut self) {
        self.other = true;
    }

    /// The core has gone on; `name` is what the name field holds.
    pub fn follow(&mut self, view: &SignInView, name: &str) -> Fields {
        let mut fields = Fields::default();
        if self.step != Some(view.step) {
            let before = self.step.replace(view.step);
            let asked = before == Some(SignInStep::Detecting);
            if asked || matches!(view.step, SignInStep::Credentials | SignInStep::Moved) {
                self.answered = true;
            }
            // A remembered address skips the first page. What is typed while a server is asked is not written over.
            if view.step == SignInStep::Address && !asked && !view.address.is_empty() {
                self.typing = true;
                fields.address = Some(view.address.clone());
            }
            // Another server: what was typed for the last one is gone.
            if view.step == SignInStep::Credentials && asked && !self.again {
                self.other = false;
                fields.name = Some(String::new());
                fields.no_password = true;
            }
        }
        if self.waits {
            match view.step {
                SignInStep::Detecting => {}
                SignInStep::Address if view.error.is_none() => {}
                step => {
                    self.waits = false;
                    fields.send = step == SignInStep::Credentials;
                }
            }
        }
        if self.chosen != view.chosen_name {
            let before = std::mem::replace(&mut self.chosen, view.chosen_name.clone());
            fields.no_password = true;
            match &self.chosen {
                Some(chosen) => fields.name = Some(chosen.clone()),
                None if before.as_deref() == Some(name) => fields.name = Some(String::new()),
                None => {}
            }
        }
        fields
    }

    /// The way back from the page that stands. What only the window knows is already changed.
    pub fn back(&mut self, view: &SignInView, name: &str) -> Back {
        match self.page(view, name) {
            Page::Waiting | Page::Services => Back::Leave,
            Page::Code => Back::CancelCode,
            Page::Password | Page::Moved if self.again => Back::Leave,
            Page::Moved => Back::ChangeAddress,
            Page::Address if self.known => Back::Leave,
            Page::Address => {
                self.picked = None;
                self.typing = false;
                if view.busy { Back::Stop } else { Back::Here }
            }
            Page::People if self.known => Back::Leave,
            Page::People => Back::ChangeAddress,
            Page::Name if view.people.is_empty() && self.known => Back::Leave,
            Page::Name if view.busy || view.people.is_empty() => {
                self.typing = true;
                Back::Stop
            }
            Page::Name => {
                self.other = false;
                Back::Here
            }
            Page::Password => {
                if view.busy {
                    self.typing = true;
                    return Back::Stop;
                }
                match view.people.iter().find(|p| p.chosen) {
                    Some(p) => Back::LetGo(p.id.clone()),
                    None => Back::ChangeAddress,
                }
            }
        }
    }
}
