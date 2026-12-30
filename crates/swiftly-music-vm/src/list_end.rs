//! **`ListEnd`: the end of every paged list on screen** (library lists, the "Alle" lists of the
//! start page, a genre's albums). One enum for the footer the screens draw under the last row,
//! built in one place from the core's [`Paging`]: nothing, "ask for more when the end appears", a
//! spinner, or "Der Rest ließ sich nicht laden." with "Erneut versuchen".

use swiftly_l10n::Translator;
use swiftly_music::list_state::Paging;

/// What stands under the last row of a paged list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListEnd {
    /// The list is complete: nothing under it.
    Complete,
    /// The server has more: reaching the end sends `LoadMore`.
    More,
    /// A further page is on its way: a spinner.
    Loading,
    /// A further page failed: the words and the button that sends `RetryMore`.
    Failed {
        /// "Der Rest ließ sich nicht laden."
        message: String,
        /// "Erneut versuchen".
        retry_label: String,
    },
}

impl ListEnd {
    /// The footer of a list whose end is `paging`.
    pub fn of(tr: &Translator, paging: Paging) -> Self {
        match paging {
            Paging::Complete => Self::Complete,
            Paging::More(_) => Self::More,
            Paging::Loading(_) => Self::Loading,
            Paging::Failed(_) => Self::Failed {
                message: tr.t("Der Rest ließ sich nicht laden."),
                retry_label: tr.t("Erneut versuchen"),
            },
        }
    }

    /// Whether reaching the end asks for the next page.
    pub fn wants_more(&self) -> bool {
        matches!(self, Self::More)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use swiftly_l10n::Locale;

    #[test]
    fn every_paging_has_its_footer() {
        let tr = Translator::new(Locale::parse("de"));
        assert_eq!(ListEnd::of(&tr, Paging::Complete), ListEnd::Complete);
        assert_eq!(ListEnd::of(&tr, Paging::More(3)), ListEnd::More);
        assert_eq!(ListEnd::of(&tr, Paging::Loading(3)), ListEnd::Loading);
        assert_eq!(
            ListEnd::of(&tr, Paging::Failed(3)),
            ListEnd::Failed {
                message: "Der Rest ließ sich nicht laden.".to_owned(),
                retry_label: "Erneut versuchen".to_owned(),
            }
        );
        let en = Translator::new(Locale::parse("en"));
        assert!(matches!(
            ListEnd::of(&en, Paging::Failed(3)),
            ListEnd::Failed { message, .. } if message == "The rest couldn’t be loaded."
        ));
    }
}
