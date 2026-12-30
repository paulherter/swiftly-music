//! What the menus offer: of a song, a page, the player, and the choices of a list.

use swiftly_l10n::{Arg, t_args, tr};
use swiftly_layout::{Point, Rect};
use swiftly_music::library_order::LibrarySort;
use swiftly_music::model::{ArtistRef, CollectionKind, CollectionRef};
use swiftly_music::offline::DownloadState;
use swiftly_music_vm as vm;
use swiftly_ui::popover::{Anchor, MenuEntry, MenuItem};

use crate::desk::Desk;
use crate::nav::Route;
use crate::view::page::{PageShown, hits};
use crate::view::settings::SettingsDo;
use crate::view::tile::Offer;
use crate::view::{Do, PageIntent, SongRef, detail, downloaded, lists, player_bar, sidebar};

/// The width of a menu, and of one that only offers a choice.
const WIDTH: f32 = crate::metric::MENU;
const CHOICES: f32 = 260.0;

/// What the menu of a song needs to know, from whichever record the page has.
struct SongMenu {
    id: String,
    next: PageIntent,
    queue: PageIntent,
    mix: PageIntent,
    /// Where its download stands, what loads it and what takes it away.
    download: (DownloadState, PageIntent, PageIntent),
    album: Option<String>,
    /// Every artist by name; where only the id is known, `artist` leads there.
    artists: Vec<ArtistRef>,
    artist: Option<String>,
    /// Takes the song out of the playlist.
    remove: Option<(String, usize)>,
}

/// The first artist by id, where the server names none that leads to a page.
fn only_artist(artists: &[ArtistRef], id: Option<&String>) -> Option<String> {
    id.filter(|_| reachable(artists).next().is_none()).cloned()
}

fn reachable(artists: &[ArtistRef]) -> impl Iterator<Item = (&str, &str)> {
    artists
        .iter()
        .filter_map(|a| a.id.as_deref().map(|id| (id, a.name.as_str())))
}

fn album_song(v: &vm::AlbumView, index: usize) -> Option<SongMenu> {
    use vm::AlbumIntent as I;
    let vm::AlbumScreen::Loaded { rows, .. } = &v.screen else {
        return None;
    };
    let row = rows.iter().find(|r| r.index == index)?;
    let page = PageIntent::Album;
    Some(SongMenu {
        id: row.id.clone(),
        next: page(I::SongPlayNext(index)),
        queue: page(I::SongAddToQueue(index)),
        mix: page(I::SongMix(index)),
        download: (
            row.download,
            page(I::DownloadSong(index)),
            page(I::RemoveSongDownload(index)),
        ),
        // This is the album.
        album: None,
        artists: row.artists.clone(),
        artist: None,
        remove: None,
    })
}

fn track(v: &vm::TrackListView, at: usize) -> Option<SongMenu> {
    use vm::TrackListIntent as I;
    let vm::TrackListScreen::Loaded { rows, .. } = &v.screen else {
        return None;
    };
    let row = rows.iter().find(|r| r.index as usize == at)?;
    let index = row.index;
    let page = PageIntent::Tracks;
    Some(SongMenu {
        id: row.id.clone(),
        next: page(I::PlayNext { index }),
        queue: page(I::AddToQueue { index }),
        mix: page(I::SongMix { index }),
        download: (
            row.download,
            page(I::DownloadSong { index }),
            page(I::RemoveSongDownload { index }),
        ),
        album: row.album_id.clone(),
        artists: row.artists.clone(),
        artist: None,
        remove: v.controls.as_ref().map(|c| (c.remove_label.clone(), at)),
    })
}

fn artist_song(v: &vm::ArtistView, at: usize, own: Option<&str>) -> Option<SongMenu> {
    use vm::ArtistIntent as I;
    let vm::ArtistScreen::Loaded { top_songs, .. } = &v.screen else {
        return None;
    };
    let row = top_songs.iter().find(|r| r.index as usize == at)?;
    let index = row.index;
    let page = PageIntent::Artist;
    Some(SongMenu {
        id: row.id.clone(),
        next: page(I::SongPlayNext { index }),
        queue: page(I::SongAddToQueue { index }),
        mix: page(I::SongMix { index }),
        download: (
            row.download,
            page(I::DownloadSong { index }),
            page(I::RemoveSongDownload { index }),
        ),
        album: row.album_id.clone(),
        // This artist's own page is open already: only the others lead somewhere.
        artists: row
            .artists
            .iter()
            .filter(|a| a.id.as_deref() != own)
            .cloned()
            .collect(),
        artist: None,
        remove: None,
    })
}

fn library_song(v: &vm::LibraryView, id: &str) -> Option<SongMenu> {
    use vm::LibraryIntent as I;
    let vm::LibraryScreen::Loaded { rows, .. } = &v.screen else {
        return None;
    };
    let row = rows.iter().find(|r| r.id == id)?;
    let id = || row.id.clone();
    let page = PageIntent::Library;
    Some(SongMenu {
        id: id(),
        next: page(I::SongPlayNext { id: id() }),
        queue: page(I::SongAddToQueue { id: id() }),
        mix: page(I::SongMix { id: id() }),
        download: (
            downloaded::state(row),
            page(I::DownloadSong { id: id() }),
            page(I::RemoveSongDownload { id: id() }),
        ),
        album: row.album_id.clone(),
        artist: only_artist(&row.artists, row.artist_id.as_ref()),
        artists: row.artists.clone(),
        remove: None,
    })
}

fn found_song(v: &vm::SearchView, id: &str) -> Option<SongMenu> {
    use vm::SearchIntent as I;
    let row = hits(&v.screen)?.songs.iter().find(|r| r.id == id)?;
    let id = || row.id.clone();
    let page = PageIntent::Search;
    Some(SongMenu {
        id: id(),
        next: page(I::SongPlayNext { id: id() }),
        queue: page(I::SongAddToQueue { id: id() }),
        mix: page(I::SongMix { id: id() }),
        download: (
            downloaded::state(row),
            page(I::DownloadSong { id: id() }),
            page(I::RemoveSongDownload { id: id() }),
        ),
        album: row.album_id.clone(),
        artist: only_artist(&row.artists, row.artist_id.as_ref()),
        artists: row.artists.clone(),
        remove: None,
    })
}

/// Puts a line between the groups that are not empty.
fn grouped(groups: Vec<Vec<MenuEntry>>) -> Vec<MenuEntry> {
    let mut out = Vec::new();
    for group in groups.into_iter().filter(|g| !g.is_empty()) {
        if !out.is_empty() {
            out.push(MenuEntry::Separator);
        }
        out.extend(group);
    }
    out
}

impl Desk {
    fn item(&self, key: &str, label: &str, glyph: &'static str, what: Do) -> MenuItem {
        MenuItem::new(self.act(key, what), label).icon(glyph)
    }

    fn entry(&self, key: &str, label: &str, glyph: &'static str, what: Do) -> MenuEntry {
        MenuEntry::Item(self.item(key, label, glyph, what))
    }

    fn next_entry(&self, what: Do) -> MenuEntry {
        self.entry("menu-next", tr("Als Nächstes"), "skip-forward", what)
    }

    fn queue_entry(&self, what: Do) -> MenuEntry {
        let label = tr("Ans Ende der Warteschlange");
        self.entry("menu-queue", label, "list-music", what)
    }

    fn add_entry(&self, subject: vm::AddSubject) -> MenuEntry {
        let what = Do::Edit(vm::PlaylistEditIntent::OpenAdd { subject });
        self.entry("menu-add", tr("Zu Playlist hinzufügen"), "plus", what)
    }

    /// Marks it or takes the mark away again, as the plus on a page does.
    fn mark_entry(&self, word: &str, on: bool, what: Do) -> MenuEntry {
        self.entry("menu-mark", word, if on { "check" } else { "plus" }, what)
    }

    /// Loads the song, stops it or takes it away, all at once: a song is quickly loaded again.
    fn download_entry(&self, state: DownloadState, load: Do, remove: Do) -> MenuEntry {
        let (label, glyph, what) = match state {
            DownloadState::NotLoaded | DownloadState::Failed => {
                (tr("Laden"), "tray-arrow-down", load)
            }
            DownloadState::Waiting | DownloadState::Loading { .. } => {
                (tr("Download stoppen"), "circle-stop", remove)
            }
            DownloadState::Loaded => (tr("Download entfernen"), "trash", remove),
        };
        self.entry("menu-download", label, glyph, what)
    }

    fn album_entry(&self, id: &str) -> MenuEntry {
        let what = Do::Open(Route::Album(id.to_owned()));
        self.entry("menu-album", tr("Zum Album"), "stack", what)
    }

    fn artist_entries(&self, artists: &[ArtistRef]) -> Vec<MenuEntry> {
        reachable(artists)
            .map(|(id, name)| {
                let label = t_args("Zu %@", &[Arg::Str(name.to_owned())]);
                let what = Do::Open(Route::Artist(id.to_owned()));
                self.entry(&format!("menu-artist:{id}"), &label, "user", what)
            })
            .collect()
    }

    fn below(&self, button: &str, at: Option<Point>) -> Option<Anchor> {
        match (at, self.frame_of(button)) {
            (Some(p), _) => Some(Anchor::Pointer(p)),
            (None, Some([x, y, w, h])) => Some(Anchor::Button(Rect { x, y, w, h })),
            (None, None) => None,
        }
    }

    pub(crate) fn open_menu(
        &mut self,
        rows: Vec<MenuEntry>,
        button: &str,
        at: Option<Point>,
        width: f32,
    ) {
        if let Some(anchor) = self.below(button, at).filter(|_| !rows.is_empty()) {
            self.show_menu(rows, anchor, width);
        }
    }

    /// "…" of a song of the page in front, at the button or at the pointer.
    pub(crate) fn song_menu(&mut self, of: &SongRef, at: Option<Point>) {
        let Some((page, route)) = self.front_page() else {
            return;
        };
        let own = match &route {
            Some(Route::Artist(id)) => Some(id.as_str()),
            _ => None,
        };
        let song = match (&page, of) {
            (PageShown::Album(v), SongRef::Index(i)) => album_song(v, *i),
            (PageShown::Tracks(v), SongRef::Index(i)) => track(v, *i),
            (PageShown::Artist(v), SongRef::Index(i)) => artist_song(v, *i, own),
            (PageShown::Library(v), SongRef::Id(id)) => library_song(v, id),
            (PageShown::Search(v), SongRef::Id(id)) => found_song(v, id),
            _ => None,
        };
        let Some(song) = song else {
            return;
        };
        let starts = vec![
            self.add_entry(vm::AddSubject::Songs { ids: vec![song.id] }),
            self.next_entry(Do::Page(song.next)),
            self.queue_entry(Do::Page(song.queue)),
            self.entry(
                "menu-mix",
                tr("Mix zu diesem Song"),
                "shuffle",
                Do::Page(song.mix),
            ),
        ];
        let (state, load, remove) = song.download;
        // Lieblingssongs are the plus of the row itself.
        let marks = vec![self.download_entry(state, Do::Page(load), Do::Page(remove))];
        let mut ways: Vec<MenuEntry> = song.album.iter().map(|id| self.album_entry(id)).collect();
        ways.extend(self.artist_entries(&song.artists));
        if let Some(id) = song.artist {
            let what = Do::Open(Route::Artist(id));
            ways.push(self.entry("menu-artist", tr("Zum Künstler"), "user", what));
        }
        let gone = song
            .remove
            .map(|(label, at)| {
                let what = Do::RemoveSong(at);
                let item = self.item("menu-remove", &label, "minus-circle", what);
                MenuEntry::Item(item.destructive())
            })
            .into_iter()
            .collect();
        let rows = grouped(vec![starts, marks, ways, gone]);
        self.open_menu(rows, &of.more_key(), at, WIDTH);
    }

    /// "Mehr" of the page in front.
    pub(crate) fn page_menu(&mut self) {
        let rows = match self.front_page() {
            Some((PageShown::Album(v), Some(Route::Album(id)))) => self.album_rows(&v, id),
            Some((PageShown::Tracks(v), Some(Route::Playlist(id)))) => self.playlist_rows(&v, id),
            _ => return,
        };
        self.open_menu(rows, detail::MORE, None, WIDTH);
    }

    fn album_rows(&self, v: &vm::AlbumView, id: String) -> Vec<MenuEntry> {
        let vm::AlbumScreen::Loaded { head, .. } = &v.screen else {
            return Vec::new();
        };
        let page = |intent| Do::Page(PageIntent::Album(intent));
        grouped(vec![
            vec![
                self.next_entry(page(vm::AlbumIntent::PlayNext)),
                self.queue_entry(page(vm::AlbumIntent::AddToQueue)),
            ],
            vec![self.add_entry(vm::AddSubject::Album { id })],
            self.artist_entries(&head.artists),
        ])
    }

    /// What changes the playlist stands only where the core gives controls.
    fn playlist_rows(&self, v: &vm::TrackListView, id: String) -> Vec<MenuEntry> {
        let page = |intent| Do::Page(PageIntent::Tracks(intent));
        let mut groups = Vec::new();
        if matches!(v.screen, vm::TrackListScreen::Loaded { .. }) {
            groups.push(vec![
                self.next_entry(page(vm::TrackListIntent::PlayAllNext)),
                self.queue_entry(page(vm::TrackListIntent::AddAllToQueue)),
            ]);
            groups.push(vec![self.add_entry(vm::AddSubject::Playlist { id })]);
        }
        if let Some(c) = &v.controls {
            let delete = self.item("menu-delete", &c.delete_label, "trash", Do::AskDelete);
            groups.push(vec![
                self.entry("menu-rename", tr("Umbenennen"), "text-t", Do::Rename),
                MenuEntry::Item(delete.destructive()),
            ]);
        }
        grouped(groups)
    }

    /// The artists a line names: the one opens at once, several stand in a menu.
    pub(crate) fn artists_menu(&mut self, artists: &[ArtistRef], line: &str) {
        let known: Vec<_> = reachable(artists)
            .map(|(id, name)| (id.to_owned(), name.to_owned()))
            .collect();
        if let [(id, _)] = known.as_slice() {
            self.open(Route::Artist(id.clone()));
            return;
        }
        let rows = known
            .into_iter()
            .map(|(id, name)| {
                let key = format!("menu-artist:{id}");
                self.entry(&key, &name, "user", Do::Open(Route::Artist(id)))
            })
            .collect();
        self.open_menu(rows, line, None, CHOICES);
    }

    /// The order of the list in front.
    pub(crate) fn sort_menu(&mut self) {
        type Set = fn(LibrarySort) -> PageIntent;
        let (choices, set): (Vec<vm::SortChoice>, Set) = match self.front_page() {
            Some((PageShown::Library(v), _)) => (v.sort_choices.clone(), |sort| {
                PageIntent::Library(vm::LibraryIntent::SetSort { sort })
            }),
            Some((PageShown::Downloaded(v), _)) => (v.sort_choices.clone(), |sort| {
                PageIntent::Downloaded(vm::DownloadedIntent::SetSort { sort })
            }),
            _ => return,
        };
        let rows = choices
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let what = Do::Page(set(c.sort));
                let action = self.act(&format!("menu-sort:{i}"), what);
                MenuEntry::Item(MenuItem::new(action, c.label.as_str()).marked(c.selected))
            })
            .collect();
        self.open_menu(rows, lists::SORT, None, CHOICES);
    }

    /// Which of the server's music libraries is shown.
    pub(crate) fn library_menu(&mut self) {
        let Some((PageShown::Library(v), _)) = self.front_page() else {
            return;
        };
        let rows = v
            .libraries
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let what = Do::Page(PageIntent::Library(vm::LibraryIntent::SelectLibrary {
                    id: l.id.clone(),
                }));
                let action = self.act(&format!("menu-library:{i}"), what);
                MenuEntry::Item(MenuItem::new(action, lists::library_name(l)).marked(l.selected))
            })
            .collect();
        self.open_menu(rows, lists::LIBRARY, None, CHOICES);
    }

    /// The orders of the sidebar's own library.
    pub(crate) fn shelf_sort_menu(&mut self) {
        let Some(view) = self.session().map(|s| s.shelf.view()) else {
            return;
        };
        let rows = (view.sort_choices.iter().enumerate())
            .map(|(i, c)| {
                let set = Do::Shelf(vm::LibraryIntent::SetSort { sort: c.sort });
                let action = self.act(&format!("menu-shelf-sort:{i}"), set);
                MenuEntry::Item(MenuItem::new(action, c.label.as_str()).marked(c.selected))
            })
            .collect();
        self.open_menu(rows, sidebar::SORT, None, CHOICES);
    }

    /// The right click on the song in the player: what a narrow bar leaves out, the ways on, sleep timer, equalizer.
    pub(crate) fn player_menu(&mut self, at: Option<Point>) {
        let bar = self.layout().bar;
        let Some(heard) = self.session().map(crate::wire::Session::heard) else {
            return;
        };
        let (now, mirrored) = (&heard.now, heard.mirrored());
        let mut extras = Vec::new();
        // Beside the song stands its plus, where there is room for it.
        if !bar.heart {
            let what = Do::Player(vm::PlayerIntent::ToggleFavourite);
            extras.push(self.mark_entry(tr("Lieblingssongs"), now.favourite, what));
        }
        if !bar.extras {
            extras.push(self.entry(
                "menu-shuffle",
                tr("Zufall"),
                "shuffle",
                Do::Player(vm::PlayerIntent::SetShuffle(!now.shuffle)),
            ));
            extras.push(self.entry(
                "menu-repeat",
                tr("Wiederholen"),
                player_bar::repeat_glyph(now.repeat),
                Do::Player(vm::PlayerIntent::CycleRepeat),
            ));
        }
        let mut song = Vec::new();
        if let Some(id) = now.track_id.clone() {
            song.push(self.add_entry(vm::AddSubject::Songs { ids: vec![id] }));
        }
        // A mix and the sleep timer are about the music here.
        if !mirrored {
            song.push(self.entry(
                "menu-mix",
                tr("Mix zu diesem Song"),
                "shuffle",
                Do::Player(vm::PlayerIntent::SongMix),
            ));
        }
        if let Some(state) = now.download {
            song.push(self.download_entry(
                state,
                Do::Player(vm::PlayerIntent::Download),
                Do::Player(vm::PlayerIntent::RemoveDownload),
            ));
        }
        let mut sound = if mirrored {
            Vec::new()
        } else {
            self.sleep_entry()
        };
        sound.push(self.equalizer_entry());
        let mut ways: Vec<MenuEntry> = now.album_id.iter().map(|id| self.album_entry(id)).collect();
        let mut artists = self.artist_entries(&now.artists);
        if artists.is_empty() {
            artists = self.artist_entries(&[ArtistRef {
                id: now.artist_id.clone(),
                name: now.artist.clone().unwrap_or_default(),
            }]);
        }
        ways.extend(artists);
        self.open_menu(
            grouped(vec![extras, song, ways, sound]),
            player_bar::SONG,
            at,
            WIDTH,
        );
    }

    /// "Einschlaf-Timer" with what is chosen, or the time that is left.
    fn sleep_entry(&self) -> Vec<MenuEntry> {
        let Some(s) = self.session() else {
            return Vec::new();
        };
        let part = s.player.sleep();
        let chosen = match part.ends_at {
            Some(at) => {
                let left = (at - s.player.mono_now()).max(0.0).ceil() as u32;
                let left = player_bar::clock_text(left);
                Some(t_args("noch %@", &[Arg::Str(left)]))
            }
            None if part.choice == vm::SleepChoice::Off => None,
            None => s
                .player
                .sleep_menu(swiftly_l10n::current_locale())
                .options
                .into_iter()
                .find(|o| o.selected)
                .map(|o| o.label),
        };
        let mut item = self
            .item("menu-sleep", tr("Einschlaf-Timer"), "moon", Do::SleepMenu)
            .opens();
        if let Some(chosen) = chosen {
            item = item.shortcut(chosen);
        }
        vec![MenuEntry::Item(item)]
    }

    /// "Equalizer" with the curve that plays.
    fn equalizer_entry(&self) -> MenuEntry {
        let preset = self.wiring().core.settings().part().eq_preset;
        let item = self.item(
            "menu-equalizer",
            tr("Equalizer"),
            "sliders-horizontal",
            Do::EqualizerMenu,
        );
        MenuEntry::Item(item.shortcut(crate::words::preset(preset)).opens())
    }

    /// The curves to choose from; the bands themselves are in the settings.
    pub(crate) fn equalizer_menu(&mut self) {
        let chosen = self.wiring().core.settings().part().eq_preset;
        let rows = vm::EqPreset::ALL
            .into_iter()
            .map(|preset| {
                let set = vm::MusicSettingsIntent::SetEqPreset(preset);
                let what = Do::Settings(SettingsDo::Set(set));
                let action = self.act(&format!("menu-equalizer:{}", preset.id()), what);
                let item = MenuItem::new(action, crate::words::preset(preset));
                MenuEntry::Item(item.marked(preset == chosen))
            })
            .collect();
        self.open_menu(rows, player_bar::SONG, None, CHOICES);
    }

    /// When the music stops.
    pub(crate) fn sleep_menu(&mut self) {
        let Some(menu) = self
            .session()
            .map(|s| s.player.sleep_menu(swiftly_l10n::current_locale()))
        else {
            return;
        };
        let rows = menu
            .options
            .iter()
            .enumerate()
            .map(|(i, o)| {
                let what = Do::Player(vm::PlayerIntent::SetSleepTimer(o.choice));
                let action = self.act(&format!("menu-sleep:{i}"), what);
                MenuEntry::Item(MenuItem::new(action, o.label.as_str()).marked(o.selected))
            })
            .collect();
        self.open_menu(rows, player_bar::SONG, None, CHOICES);
    }

    /// The right click on a song of the queue: a place up or down, or out.
    pub(crate) fn queue_menu(&mut self, entry: u64, at: Option<Point>) {
        let Some((up, down)) = self.queue_neighbours(entry) else {
            return;
        };
        let mut moves = Vec::new();
        if up {
            let what = Do::QueueStep(entry, -1);
            moves.push(self.entry("menu-up", tr("Nach oben"), "caret-up", what));
        }
        if down {
            let what = Do::QueueStep(entry, 1);
            moves.push(self.entry("menu-down", tr("Nach unten"), "caret-down", what));
        }
        let out = Do::Player(vm::PlayerIntent::RemoveFromQueue(entry));
        let out = self.item("menu-out", tr("Entfernen"), "minus-circle", out);
        let rows = grouped(vec![moves, vec![MenuEntry::Item(out.destructive())]]);
        self.open_menu(rows, &format!("queue:{entry}"), at, CHOICES);
    }

    /// The right click on an album, a playlist or an artist: what plays it, then what is kept and changed of it.
    pub(crate) fn tile_menu(&mut self, offer: &Offer, at: Option<Point>) {
        use vm::CollectionAction as A;
        let (of, id) = (&offer.of, || offer.of.id.clone());
        let run = |action| Do::Collect(of.clone(), action);
        let artist = of.kind == CollectionKind::Artist;
        let (play, shuffle) = if artist {
            let what = |shuffled| Do::PlayArtist { id: id(), shuffled };
            (what(false), what(true))
        } else {
            (Do::PlayCollection(of.clone()), run(A::Shuffle))
        };
        let mut starts = vec![
            self.entry("menu-play", tr("Abspielen"), "play.fill", play),
            self.entry("menu-shuffle", tr("Zufall"), "shuffle", shuffle),
        ];
        let mut rest = Vec::new();
        if !artist {
            starts.push(self.next_entry(run(A::PlayNext)));
            starts.push(self.queue_entry(run(A::AddToQueue)));
            let album = of.kind == CollectionKind::Album;
            rest.push(self.add_entry(if album {
                vm::AddSubject::Album { id: id() }
            } else {
                vm::AddSubject::Playlist { id: id() }
            }));
            if let Some(on) = offer.favourite.filter(|_| album) {
                let turned = if on { A::Unfavourite } else { A::Favourite };
                rest.push(self.mark_entry(tr("Merken (Musik)"), on, run(turned)));
            }
            if let Some(state) = offer.download {
                // What is loaded goes only after a question, as on the page.
                let what = Do::Download {
                    state,
                    load: Box::new(run(A::Download)),
                    remove: Box::new(run(A::RemoveDownload)),
                };
                rest.push(self.download_entry(state, what.clone(), what));
            }
            if let Some(artist) = &offer.artist {
                let what = Do::Open(Route::Artist(artist.clone()));
                rest.push(self.entry("menu-artist", tr("Zum Künstler"), "user", what));
            }
            if album {
                let what = Do::Open(Route::Album(id()));
                rest.push(self.entry("menu-open", tr("Album öffnen"), "caret-right", what));
            }
            if offer.edits {
                let name = || of.title.clone();
                let rename = Do::RenameThat {
                    id: id(),
                    name: name(),
                };
                rest.push(self.entry("menu-rename", tr("Umbenennen"), "pencil-simple", rename));
                let delete = Do::Edit(vm::PlaylistEditIntent::AskDelete {
                    playlist_id: id(),
                    name: name(),
                });
                let item = self.item("menu-delete", tr("Playlist löschen"), "trash", delete);
                rest.push(MenuEntry::Item(item.destructive()));
            }
        }
        self.open_menu(grouped(vec![starts, rest]), &offer.key, at, WIDTH);
    }

    /// The right click on a tile of what is on this computer.
    pub(crate) fn stored_menu(&mut self, key: &str, at: Option<Point>) {
        let Some((PageShown::Downloaded(v), _)) = self.front_page() else {
            return;
        };
        let vm::DownloadedScreen::Loaded { rows } = &v.screen else {
            return;
        };
        let Some(row) = rows.iter().find(|r| r.key == key) else {
            return;
        };
        let state = downloaded::state(row);
        let album = row.kind == vm::EntityKind::Album;
        let heart = row.id == downloaded::HEART;
        let mut starts = Vec::new();
        if !heart {
            let kind = if album {
                CollectionKind::Album
            } else {
                CollectionKind::Playlist
            };
            let of = CollectionRef::new(kind, row.id.clone(), row.title.clone());
            let play = Do::PlayCollection(of);
            starts.push(self.entry("menu-play", tr("Abspielen"), "play.fill", play));
        }
        if !heart && row.key != downloaded::SINGLES {
            let id = row.id.clone();
            starts.push(self.add_entry(if album {
                vm::AddSubject::Album { id }
            } else {
                vm::AddSubject::Playlist { id }
            }));
        }
        let remove = Do::Page(PageIntent::Downloaded(vm::DownloadedIntent::Remove {
            key: row.key.clone(),
        }));
        let runs = matches!(
            state,
            DownloadState::Waiting | DownloadState::Loading { .. }
        );
        let last = if runs {
            self.entry(
                "menu-download",
                tr("Download stoppen"),
                "circle-stop",
                remove,
            )
        } else {
            // It asks first, also about one that failed halfway.
            let what = Do::Download {
                state: DownloadState::Loaded,
                load: Box::new(Do::Hold),
                remove: Box::new(remove),
            };
            let label = tr("Download entfernen");
            let item = self.item("menu-download", label, "trash", what);
            MenuEntry::Item(item.destructive())
        };
        let button = format!("tile:stored:{key}");
        self.open_menu(grouped(vec![starts, vec![last]]), &button, at, WIDTH);
    }
}
