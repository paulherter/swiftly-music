//! An artist plays from the menu of a tile what the page plays: the best known songs, or the albums while nothing was heard yet.
//! The core plays an artist without the page only shuffled the same way, so the page is loaded unseen (`AlbumOpen.playArtist`).

use swiftly_music::model::{CollectionKind, CollectionRef};
use swiftly_music_vm as vm;

use super::{Desk, Phase};
use crate::net::MusicTransport;
use crate::view::Do;
use crate::wire::Open;

/// The artist while the page loads.
pub(super) struct ArtistPlay {
    id: String,
    shuffled: bool,
    page: Open<vm::ArtistVm<MusicTransport>>,
}

/// Whether this starts other music: an artist that still loads must not come after it.
pub(super) fn is_newer(what: &Do) -> bool {
    matches!(
        what,
        Do::PlayCollection(_)
            | Do::PagePlay(_)
            | Do::Collect(_, vm::CollectionAction::Shuffle | vm::CollectionAction::Mix)
            | Do::TakeOverQueue
    )
}

impl Desk {
    pub(super) fn forget_artist_play(&mut self) {
        if let Phase::Main(m) = &mut self.phase {
            m.artist_play = None;
        }
    }

    /// Loads the artist to play; the same wish twice changes nothing.
    pub(super) fn play_artist(&mut self, id: &str, shuffled: bool) {
        self.remember_word();
        if let Phase::Main(m) = &mut self.phase
            && !m
                .artist_play
                .as_ref()
                .is_some_and(|p| p.id == id && p.shuffled == shuffled)
        {
            m.artist_play = Some(ArtistPlay {
                id: id.to_owned(),
                shuffled,
                page: self.wiring.artist(&m.session, id),
            });
        }
    }

    /// Plays once the page is there, or says why there is none.
    pub(super) fn follow_artist_play(&mut self, now: f64) {
        let Phase::Main(m) = &mut self.phase else {
            return;
        };
        let Some(play) = &m.artist_play else {
            return;
        };
        let view = play.page.vm.view();
        let said = match &view.screen {
            vm::ArtistScreen::Loading => return,
            vm::ArtistScreen::Error { message, .. } => Some(message.clone()),
            vm::ArtistScreen::Loaded {
                albums, singles, ..
            } => {
                let of_their_own = !(albums.is_empty() && singles.is_empty());
                if play.shuffled && view.outage.is_none() && of_their_own {
                    // The core shuffles every song, and drops them when something newer is asked for meanwhile.
                    m.session.collection.send(vm::CollectionIntent::Run {
                        reference: CollectionRef::new(CollectionKind::Artist, play.id.clone(), ""),
                        action: vm::CollectionAction::Shuffle,
                    });
                } else {
                    play.page.vm.send(if play.shuffled {
                        vm::ArtistIntent::Shuffle
                    } else {
                        vm::ArtistIntent::PlayTop
                    });
                }
                m.session.start.send(vm::StartIntent::RecentChanged);
                None
            }
        };
        m.artist_play = None;
        if let Some(text) = said {
            self.say(text, None, now);
        }
    }
}
