//! "Erweitert" of the sign-in: the own headers a service in front of the server asks for (`AdvancedSection.swift`). They go
//! to the core with the address and are forgotten here with the sign-in.

use swiftly_jellyfin::OwnHeaders;
use swiftly_music_vm as vm;

use super::settings::{header_ready, put_header};
use super::{Desk, shown_field};
use crate::view::{AdvancedShown, Field};

/// What was entered before the sign-in. The values are secrets: they are never logged, and drawn as dots.
#[derive(Default)]
pub(super) struct WayHeaders {
    open: bool,
    all: Vec<vm::OwnHeader>,
}

impl Desk {
    /// Whether "Erweitert" stands open under the address.
    pub(super) fn asks_way_headers(&self) -> bool {
        self.way_headers.open && self.sign_in_page == Some(crate::sign_in_way::Page::Address)
    }

    pub(super) fn way_headers_shown(&self) -> Option<AdvancedShown> {
        let name = self.fields.text(Field::HeaderName);
        let (ready, locked) = header_ready(false, name, self.fields.text(Field::HeaderValue));
        self.way_headers.open.then(|| AdvancedShown {
            names: self
                .way_headers
                .all
                .iter()
                .map(|h| h.name.clone())
                .collect(),
            name: shown_field(&self.fields, Field::HeaderName),
            value: shown_field(&self.fields, Field::HeaderValue),
            ready,
            locked,
        })
    }

    /// Opens and closes the part. What was entered stays and goes along either way.
    pub(super) fn toggle_way_headers(&mut self, now: f64) {
        self.way_headers.open = !self.way_headers.open;
        let to = if self.way_headers.open {
            Field::HeaderName
        } else {
            Field::Address
        };
        self.fields.focus(to, now);
    }

    /// The typed header joins the others, and the fields wait for the next one.
    pub(super) fn add_way_header(&mut self, now: f64) {
        let before = self.way_headers.all.len();
        self.way_headers.all = self.headers_for_the_way();
        if self.way_headers.all.len() == before && !self.typed_is_kept() {
            return;
        }
        self.fields.set_text(Field::HeaderName, "");
        self.fields.set_text(Field::HeaderValue, "");
        self.fields.focus(Field::HeaderName, now);
    }

    /// Whether the typed name is among the kept ones.
    fn typed_is_kept(&self) -> bool {
        let name = self.fields.text(Field::HeaderName).trim();
        self.way_headers
            .all
            .iter()
            .any(|h| h.name.eq_ignore_ascii_case(name))
    }

    pub(super) fn drop_way_header(&mut self, name: &str) {
        self.way_headers.all.retain(|h| h.name != name);
    }

    /// The headers for the address: the kept ones, and the one that is typed but not added yet.
    pub(super) fn headers_for_the_way(&self) -> Vec<vm::OwnHeader> {
        let mut all = self.way_headers.all.clone();
        let name = self.fields.text(Field::HeaderName).trim();
        let value = self.fields.text(Field::HeaderValue).trim();
        if self.way_headers.open && header_ready(false, name, value).0 {
            put_header(&mut all, None, name, value);
        }
        OwnHeaders::cleaned(&all)
    }

    /// The sign-in is over: nothing of it stays.
    pub(super) fn forget_way_headers(&mut self) {
        self.way_headers = WayHeaders::default();
        self.fields.set_text(Field::HeaderName, "");
        self.fields.set_text(Field::HeaderValue, "");
    }
}
