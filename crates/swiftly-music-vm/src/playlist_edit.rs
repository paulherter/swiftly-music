//! **Editing playlists**: the "Zu Playlist hinzufügen" sheet, creating, renaming and deleting
//! ([`PlaylistEditVm`]), and the pieces the playlist page shares with it ([`EditState`],
//! [`EditControls`], the rules for what may be edited).
//!
//! One enum per edit: [`PlaylistEditScreen`] for the sheet, [`EditState`] for the playlist page
//! ([`crate::TrackListVm`]). The transitions of each live in one function. Rules:
//!
//! * Only the user's own playlists are editable (Subsonic names an owner; Jellyfin lists only the
//!   user's own). Lieblingssongs are the favourites and stay read-only here.
//! * Offline (the host said so with `SetOnline`, or the request failed for lack of a connection):
//!   nothing is sent, the state says [`EditState::Offline`] / [`PlaylistEditScreen::Offline`] and
//!   nothing is changed in silence.
//! * A refusal by the server is shown in words; the page takes its optimistic change back.
//! * After the server said yes, every playlist list in the app refreshes (`MusicCore`'s
//!   playlist bell).

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use swiftly_l10n::{Arg, Locale, Translator};
use swiftly_music::model::{
    CollectionKind, CollectionRef, Playlist, PlaylistEntryId, SourceKind, Track,
};
use swiftly_music::playlist_order;
use swiftly_music::{MusicError, MusicSource};
use swiftly_net::{ErrorKind, HttpTransport};
use swiftly_runtime::bell::Changed;

use crate::cell::Cell;
use crate::core::{DownloadRequest, MusicCore};
use crate::sign_in_text::music_error_text;
use crate::view::ImageUrls;

/// Where an edit of the playlist page stands (the page's one edit enum).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditState {
    /// Nothing is being saved.
    Idle,
    /// A change is on its way to the server; the page already shows it.
    Saving,
    /// Not sent: there is no connection. Nothing changed.
    Offline,
    /// The server refused; the page took its change back. The words are in the view's notice.
    Failed,
    /// The playlist is gone from the server: the page closes.
    Deleted,
}

/// What the playlist page offers for editing, with its texts. `None` in the view means read-only
/// (Lieblingssongs, mixes, a playlist of someone else).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditControls {
    /// The playlist's name now (the rename field's start value).
    pub name: String,
    /// Title of the rename question: "Umbenennen".
    pub rename_title: String,
    /// Its button: "Sichern".
    pub rename_button: String,
    /// "Löschen" (the menu entry and the button of the question).
    pub delete_label: String,
    /// "„Road trip“ löschen?"
    pub delete_title: String,
    /// "Die Playlist ist dann auch auf dem Server weg. Die Songs bleiben."
    pub delete_message: String,
    /// "Entfernen" (the swipe and the minus of a row).
    pub remove_label: String,
    /// "Zu Playlist hinzufügen" (the menu entry; opens [`PlaylistEditVm`]).
    pub add_label: String,
}

pub(crate) fn controls_of(tr: &Translator, name: &str) -> EditControls {
    EditControls {
        name: name.to_owned(),
        rename_title: tr.t("Umbenennen"),
        rename_button: tr.t("Sichern"),
        delete_label: tr.t("Löschen"),
        delete_title: tr.t_args("„%@“ löschen?", &[Arg::Str(name.to_owned())]),
        delete_message: tr.t("Die Playlist ist dann auch auf dem Server weg. Die Songs bleiben."),
        remove_label: tr.t("Entfernen"),
        add_label: tr.t("Zu Playlist hinzufügen"),
    }
}

/// Whether the user may change this playlist: the server names no owner (Jellyfin), or names
/// the user.
pub(crate) fn editable(source: &dyn MusicSource, playlist: &Playlist) -> bool {
    match &playlist.owner {
        None => true,
        Some(owner) => owner.to_lowercase() == source.user_name().to_lowercase(),
    }
}

/// Whether the request failed for lack of a connection (`NSURLError`: not connected -1009,
/// connection lost -1005, cannot connect -1004, timed out -1001).
pub(crate) fn is_offline(error: &MusicError) -> bool {
    matches!(
        error,
        MusicError::Net(ErrorKind::Network {
            code: -1009 | -1005 | -1004 | -1001
        })
    )
}

/// The words for a failed edit, and the state that goes with them.
pub(crate) fn failure_of(tr: &Translator, error: &MusicError) -> (EditState, String) {
    if is_offline(error) {
        (EditState::Offline, offline_text(tr))
    } else {
        (EditState::Failed, music_error_text(tr, error))
    }
}

pub(crate) fn offline_text(tr: &Translator) -> String {
    tr.t("Keine Verbindung zum Server. Die Änderung an der Playlist wurde nicht gespeichert.")
}

pub(crate) fn busy_text(tr: &Translator) -> String {
    tr.t("Einen Moment, die letzte Änderung wird noch gespeichert.")
}

/// Subsonic names an entry by its place: after a change the places must be counted anew.
pub(crate) fn renumber(kind: SourceKind, entry_ids: &mut Vec<PlaylistEntryId>) {
    if kind == SourceKind::Subsonic {
        *entry_ids = (0..entry_ids.len())
            .map(|i| PlaylistEntryId(i.to_string()))
            .collect();
    }
}

/// **The server deleted this playlist because the user asked here**: its download goes too. Not for
/// a playlist that merely did not answer (`SmartDownloadsVm` keeps those).
pub(crate) fn drop_download<T: HttpTransport + 'static>(
    core: &MusicCore<T>,
    source: &dyn MusicSource,
    id: &str,
) {
    let key = CollectionRef::new(CollectionKind::Playlist, id, "").key();
    // The downloads are those of the active account.
    let active = core
        .active_source()
        .is_some_and(|s| s.account() == source.account());
    if active && core.downloads().collections.contains_key(&key) {
        core.request_download(DownloadRequest::RemoveCollection { key });
    }
}

/// `list` with `item` put back at `index` (the inverse of taking it out).
pub(crate) fn inserted<T: Clone>(list: &[T], index: usize, item: T) -> Vec<T> {
    let mut result = list.to_vec();
    result.insert(index.min(result.len()), item);
    result
}

// ---------------------------------------------------------------------------------- the sheet

/// What "Zu Playlist hinzufügen" adds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddSubject {
    /// These songs (ids; the row's `id`).
    Songs {
        /// The track ids, in order.
        ids: Vec<String>,
    },
    /// All songs of an album.
    Album {
        /// The album's id.
        id: String,
    },
    /// All songs of a playlist.
    Playlist {
        /// The playlist's id.
        id: String,
    },
}

/// A playlist in the sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct PickerRow {
    /// The playlist's id.
    pub id: String,
    /// Its name.
    pub name: String,
    /// "12 Songs" when the server says.
    pub line: Option<String>,
    /// Its cover.
    pub cover: Option<ImageUrls>,
}

/// The sheet as one enum.
#[derive(Debug, Clone, PartialEq)]
pub enum PlaylistEditScreen {
    /// No sheet.
    Closed,
    /// Loading the songs and the list of playlists.
    Loading,
    /// "Zu Playlist hinzufügen": the user's own playlists, newest change first; above them the
    /// "Neue Playlist" row.
    Picker {
        /// "Zu Playlist hinzufügen".
        title: String,
        /// "Neue Playlist" (the row; the screen then asks for a name and sends `Create`).
        new_label: String,
        /// The playlists.
        rows: Vec<PickerRow>,
    },
    /// Some of the songs stand in the playlist already: "trotzdem hinzufügen?".
    AlreadyIn {
        /// The playlist's id (for `AddAnyway`).
        playlist_id: String,
        /// "Schon in der Playlist".
        title: String,
        /// "Der Song steht schon in „x“." / "Ein Teil davon steht schon in „x“."
        message: String,
        /// "Trotzdem hinzufügen".
        add_label: String,
    },
    /// "„x“ löschen?" before a delete.
    ConfirmDelete {
        /// The playlist's id.
        playlist_id: String,
        /// Title of the question.
        title: String,
        /// What is lost.
        message: String,
        /// "Löschen".
        action_label: String,
    },
    /// Waiting for the server.
    Saving,
    /// It worked: show `message` as a short note and close.
    Done {
        /// "In „x“ gelegt." / "Playlist angelegt." / "Playlist gelöscht."
        message: String,
    },
    /// Not sent: no connection. Nothing changed.
    Offline {
        /// In words.
        message: String,
    },
    /// The server refused (or the songs could not be read).
    Failed {
        /// In words.
        message: String,
    },
}

/// The one part of [`PlaylistEditVm`].
#[derive(Debug, Clone, PartialEq)]
pub struct PlaylistEditView {
    /// The sheet.
    pub screen: PlaylistEditScreen,
}

/// What the screen can ask of [`PlaylistEditVm`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaylistEditIntent {
    /// "Zu Playlist hinzufügen" was chosen for `subject`.
    OpenAdd {
        /// What to add.
        subject: AddSubject,
    },
    /// A new playlist with this name; holds the open subject's songs, or nothing when the sheet
    /// was not opened for songs (the library's "Neue Playlist").
    Create {
        /// The name the user typed.
        name: String,
    },
    /// A tap on a playlist row: adds the subject at its end (asks first when a song is in already).
    AddTo {
        /// The playlist's id.
        playlist_id: String,
    },
    /// "Trotzdem hinzufügen".
    AddAnyway {
        /// The playlist's id.
        playlist_id: String,
    },
    /// Renames a playlist (a row of the library).
    Rename {
        /// The playlist's id.
        playlist_id: String,
        /// The new name.
        name: String,
    },
    /// Asks "löschen?" for a playlist of the library.
    AskDelete {
        /// The playlist's id.
        playlist_id: String,
        /// Its name (for the question).
        name: String,
    },
    /// "Löschen" in the question.
    ConfirmDelete,
    /// Closes the sheet (also after `Done`, `Offline`, `Failed`).
    Close,
    /// The device's network state.
    SetOnline {
        /// Whether there is a network.
        online: bool,
    },
}

struct Live {
    screen: PlaylistEditScreen,
    subject: Vec<Track>,
    pending_delete: Option<String>,
    online: bool,
    run: u64,
    /// Songs of which only a part reached the playlist before the server went away.
    partly: Option<Partly>,
}

/// An addition that broke off: the next try sends the rest, not everything again.
#[derive(Clone)]
struct Partly {
    playlist_id: String,
    /// The name of a playlist that was made for these songs.
    made_as: Option<String>,
    /// The songs that were to be added.
    songs: Vec<String>,
    /// How many of them the server took for certain.
    sent: usize,
}

impl Partly {
    /// The songs that are still missing from what the playlist holds now; `None` when this is not
    /// the rest of that addition.
    fn rest(&self, songs: &[Track], held: &[Track]) -> Option<Vec<Track>> {
        if !ids_of(songs).eq(self.songs.iter().map(String::as_str)) {
            return None;
        }
        let held: Vec<&str> = ids_of(held).collect();
        let taken = |n: usize| -> bool {
            let part = self.songs.get(..n).unwrap_or_default();
            held.len() >= n
                && held
                    .iter()
                    .rev()
                    .zip(part.iter().rev())
                    .all(|(a, b)| *a == b.as_str())
        };
        // The answer to the last bundle may have been lost on its way back.
        let next = songs.len().min(self.sent + playlist_order::BUNDLE_SIZE);
        let from = [next, self.sent]
            .into_iter()
            .find(|n| *n > 0 && taken(*n))?;
        songs.get(from..).map(<[Track]>::to_vec)
    }
}

fn ids_of(tracks: &[Track]) -> impl Iterator<Item = &str> {
    tracks.iter().map(|t| t.id.as_str())
}

struct Shell<T: HttpTransport + 'static> {
    core: MusicCore<T>,
    translator: Translator,
    live: Mutex<Live>,
    cell: Cell<PlaylistEditView>,
}

/// The sheet and the edits of playlists that have no page of their own open.
pub struct PlaylistEditVm<T: HttpTransport + 'static> {
    shell: Arc<Shell<T>>,
}

impl<T: HttpTransport + 'static> Clone for PlaylistEditVm<T> {
    fn clone(&self) -> Self {
        Self {
            shell: Arc::clone(&self.shell),
        }
    }
}

impl<T: HttpTransport + 'static> PlaylistEditVm<T> {
    /// A closed sheet on the core's active account; texts in `locale`.
    pub fn new(core: MusicCore<T>, locale: Locale) -> Self {
        Self {
            shell: Arc::new(Shell {
                core,
                translator: Translator::new(locale),
                live: Mutex::new(Live {
                    screen: PlaylistEditScreen::Closed,
                    subject: Vec::new(),
                    pending_delete: None,
                    online: true,
                    run: 0,
                    partly: None,
                }),
                cell: Cell::new(PlaylistEditView {
                    screen: PlaylistEditScreen::Closed,
                }),
            }),
        }
    }

    fn live(&self) -> MutexGuard<'_, Live> {
        self.shell
            .live
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// What the sheet shows now.
    pub fn view(&self) -> Arc<PlaylistEditView> {
        self.shell.cell.get()
    }

    /// The version of the view model.
    pub fn version(&self) -> u64 {
        self.shell.cell.version()
    }

    /// Waits until the view model is newer than `seen`.
    pub fn changed(&self, seen: u64) -> Changed {
        self.shell.cell.changed(seen)
    }

    fn tr(&self) -> &Translator {
        &self.shell.translator
    }

    /// The only place that changes the screen.
    fn go(&self, screen: PlaylistEditScreen) {
        self.live().screen = screen.clone();
        self.shell.cell.put(PlaylistEditView { screen });
    }

    /// An intent from the screen. Never blocks.
    pub fn send(&self, intent: PlaylistEditIntent) {
        match intent {
            PlaylistEditIntent::OpenAdd { subject } => self.open_add(subject),
            PlaylistEditIntent::Create { name } => self.create(&name),
            PlaylistEditIntent::AddTo { playlist_id } => self.add_to(&playlist_id, true),
            PlaylistEditIntent::AddAnyway { playlist_id } => self.add_to(&playlist_id, false),
            PlaylistEditIntent::Rename { playlist_id, name } => self.rename(&playlist_id, &name),
            PlaylistEditIntent::AskDelete { playlist_id, name } => {
                let tr = self.tr();
                let controls = controls_of(tr, &name);
                self.live().pending_delete = Some(playlist_id.clone());
                self.go(PlaylistEditScreen::ConfirmDelete {
                    playlist_id,
                    title: controls.delete_title,
                    message: controls.delete_message,
                    action_label: controls.delete_label,
                });
            }
            PlaylistEditIntent::ConfirmDelete => self.confirm_delete(),
            PlaylistEditIntent::Close => {
                {
                    let mut live = self.live();
                    live.run += 1;
                    live.subject.clear();
                    live.pending_delete = None;
                }
                self.go(PlaylistEditScreen::Closed);
            }
            PlaylistEditIntent::SetOnline { online } => self.live().online = online,
        }
    }

    // ---- guards

    /// The source and a new run number, or the sheet says why not.
    fn begin(&self) -> Option<(Arc<dyn MusicSource>, u64)> {
        let Some(source) = self.shell.core.active_source() else {
            self.go(PlaylistEditScreen::Failed {
                message: music_error_text(self.tr(), &MusicError::NotSignedIn),
            });
            return None;
        };
        let mut live = self.live();
        live.run += 1;
        Some((source, live.run))
    }

    fn refuse_offline(&self) -> bool {
        if self.live().online {
            return false;
        }
        self.go(PlaylistEditScreen::Offline {
            message: offline_text(self.tr()),
        });
        true
    }

    fn spawn(&self, task: impl std::future::Future<Output = ()> + Send + 'static) {
        self.shell.core.inner().host.spawner.spawn(Box::pin(task));
    }

    /// The run is still the newest (the sheet was not closed or reopened meanwhile).
    fn current(&self, run: u64) -> bool {
        self.live().run == run
    }

    fn failed(&self, error: &MusicError) {
        let (state, message) = failure_of(self.tr(), error);
        self.go(match state {
            EditState::Offline => PlaylistEditScreen::Offline { message },
            _ => PlaylistEditScreen::Failed { message },
        });
    }

    fn succeeded(&self, message: String) {
        self.live().subject.clear();
        self.go(PlaylistEditScreen::Done { message });
        self.shell.core.announce_playlists();
    }

    // ---- opening

    fn open_add(&self, subject: AddSubject) {
        if self.refuse_offline() {
            return;
        }
        let Some((source, run)) = self.begin() else {
            return;
        };
        self.go(PlaylistEditScreen::Loading);
        let me = self.clone();
        self.spawn(async move {
            let songs = match &subject {
                // Servers take the id; the rest of the song is not needed for adding.
                AddSubject::Songs { ids } => Ok(ids.iter().map(|id| Track::new(id, "")).collect()),
                AddSubject::Album { id } => source.album(id).await.map(|d| d.tracks),
                AddSubject::Playlist { id } => source.playlist(id).await.map(|d| d.tracks),
            };
            let result = match songs {
                Ok(songs) => source.playlists().await.map(|lists| (songs, lists)),
                Err(e) => Err(e),
            };
            if !me.current(run) {
                return;
            }
            match result {
                Ok((songs, lists)) if songs.is_empty() => {
                    let _ = lists;
                    me.send(PlaylistEditIntent::Close);
                }
                Ok((songs, lists)) => me.opened(&*source, songs, lists),
                Err(error) => me.failed(&error),
            }
        });
    }

    fn opened(&self, source: &dyn MusicSource, songs: Vec<Track>, lists: Vec<Playlist>) {
        let tr = self.tr();
        let mut own: Vec<Playlist> = lists.into_iter().filter(|p| editable(source, p)).collect();
        // Newest change first; the sort is stable, so equal ones keep the server's order.
        own.sort_by_key(|p| std::cmp::Reverse(p.changed.unwrap_or(i64::MIN)));
        let rows = own
            .iter()
            .map(|p| PickerRow {
                id: p.id.clone(),
                name: p.name.clone(),
                line: p
                    .track_count
                    .map(|n| crate::rows::songs_text(tr, n as usize)),
                cover: p.image.as_ref().map(|i| ImageUrls::of(source, i)),
            })
            .collect();
        self.live().subject = songs;
        self.go(PlaylistEditScreen::Picker {
            title: tr.t("Zu Playlist hinzufügen"),
            new_label: tr.t("Neue Playlist"),
            rows,
        });
    }

    // ---- create

    fn create(&self, name: &str) {
        let name = name.trim().to_owned();
        if name.is_empty() {
            self.go(PlaylistEditScreen::Failed {
                message: self.tr().t("Der Name darf nicht leer sein."),
            });
            return;
        }
        if self.refuse_offline() {
            return;
        }
        let Some((source, run)) = self.begin() else {
            return;
        };
        let songs = self.live().subject.clone();
        self.go(PlaylistEditScreen::Saving);
        let me = self.clone();
        self.spawn(async move {
            let made = me.live().partly.clone().filter(|p| {
                p.made_as.as_ref() == Some(&name)
                    && ids_of(&songs).eq(p.songs.iter().map(String::as_str))
            });
            let result = match made {
                // The last try made the playlist and broke off behind it.
                Some(made) => me.append_rest(&source, &made).await,
                None => me.make(&source, &name, &songs).await,
            };
            if !me.current(run) {
                return;
            }
            match result {
                Ok(()) if songs.is_empty() => me.succeeded(me.tr().t("Playlist angelegt.")),
                Ok(()) => {
                    me.succeeded(me.tr().t_args("In „%@“ gelegt.", &[Arg::Str(name.clone())]))
                }
                Err(error) => me.failed(&error),
            }
        });
    }

    // ---- add

    fn add_to(&self, playlist_id: &str, check: bool) {
        if self.refuse_offline() {
            return;
        }
        let songs = self.live().subject.clone();
        if songs.is_empty() {
            return;
        }
        let Some((source, run)) = self.begin() else {
            return;
        };
        self.go(PlaylistEditScreen::Saving);
        let me = self.clone();
        let id = playlist_id.to_owned();
        self.spawn(async move {
            let detail = source.playlist(&id).await;
            if !me.current(run) {
                return;
            }
            let detail = match detail {
                Ok(d) => d,
                Err(error) => return me.failed(&error),
            };
            let name = detail.playlist.name.clone();
            let partly = me.live().partly.clone().filter(|p| p.playlist_id == id);
            let rest = partly.and_then(|p| p.rest(&songs, &detail.tracks));
            if rest.is_none()
                && check
                && !playlist_order::already_in(&songs, &detail.tracks).is_empty()
            {
                let tr = me.tr();
                me.go(PlaylistEditScreen::AlreadyIn {
                    playlist_id: id,
                    title: tr.t("Schon in der Playlist"),
                    message: if songs.len() == 1 {
                        tr.t_args("Der Song steht schon in „%@“.", &[Arg::Str(name)])
                    } else {
                        tr.t_args("Ein Teil davon steht schon in „%@“.", &[Arg::Str(name)])
                    },
                    add_label: tr.t("Trotzdem hinzufügen"),
                });
                return;
            }
            let sent = rest.map_or(0, |rest| songs.len() - rest.len());
            let result = me.append(&source, &id, None, &songs, sent).await;
            if !me.current(run) {
                return;
            }
            match result {
                Ok(()) => me.succeeded(me.tr().t_args("In „%@“ gelegt.", &[Arg::Str(name)])),
                Err(error) => me.failed(&error),
            }
        });
    }

    /// Makes the playlist with the first songs, then adds the others.
    async fn make(
        &self,
        source: &Arc<dyn MusicSource>,
        name: &str,
        songs: &[Track],
    ) -> Result<(), MusicError> {
        let first = songs.len().min(playlist_order::BUNDLE_SIZE);
        let head = songs.get(..first).unwrap_or_default();
        let made = source.create_playlist(name, head).await?;
        self.append(source, &made.id, Some(name), songs, first)
            .await
    }

    /// The rest of a playlist that was made and not filled.
    async fn append_rest(
        &self,
        source: &Arc<dyn MusicSource>,
        partly: &Partly,
    ) -> Result<(), MusicError> {
        let held = source.playlist(&partly.playlist_id).await?.tracks;
        let songs: Vec<Track> = partly.songs.iter().map(|id| Track::new(id, "")).collect();
        let rest = partly.rest(&songs, &held);
        let sent = rest.map_or(partly.sent, |rest| songs.len() - rest.len());
        self.append(
            source,
            &partly.playlist_id,
            partly.made_as.as_deref(),
            &songs,
            sent,
        )
        .await
    }

    /// Adds what comes after the first `sent` songs, bundle by bundle, and remembers how far it
    /// came when the server goes away.
    async fn append(
        &self,
        source: &Arc<dyn MusicSource>,
        id: &str,
        made_as: Option<&str>,
        songs: &[Track],
        mut sent: usize,
    ) -> Result<(), MusicError> {
        for bundle in playlist_order::standard_bundles(songs.get(sent..).unwrap_or_default()) {
            if let Err(error) = source.append_to_playlist(id, &bundle).await {
                // Nothing went through yet, or that is unknown: the next try looks at the list.
                self.live().partly = Some(Partly {
                    playlist_id: id.to_owned(),
                    made_as: made_as.map(str::to_owned),
                    songs: ids_of(songs).map(str::to_owned).collect(),
                    sent,
                });
                if sent > 0 {
                    self.shell.core.announce_playlists();
                }
                return Err(error);
            }
            sent += bundle.len();
        }
        self.live().partly = None;
        Ok(())
    }

    // ---- rename and delete

    fn rename(&self, playlist_id: &str, name: &str) {
        let name = name.trim().to_owned();
        if name.is_empty() {
            self.go(PlaylistEditScreen::Failed {
                message: self.tr().t("Der Name darf nicht leer sein."),
            });
            return;
        }
        if self.refuse_offline() {
            return;
        }
        let Some((source, run)) = self.begin() else {
            return;
        };
        self.go(PlaylistEditScreen::Saving);
        let me = self.clone();
        let id = playlist_id.to_owned();
        self.spawn(async move {
            let result = source.rename_playlist(&id, &name).await;
            if result.is_ok() {
                me.shell.core.announce_playlist_page(&id, Some(&name));
            }
            if !me.current(run) {
                return;
            }
            match result {
                Ok(()) => {
                    me.go(PlaylistEditScreen::Closed);
                    me.shell.core.announce_playlists();
                }
                Err(error) => me.failed(&error),
            }
        });
    }

    fn confirm_delete(&self) {
        let Some(id) = self.live().pending_delete.take() else {
            return;
        };
        if self.refuse_offline() {
            return;
        }
        let Some((source, run)) = self.begin() else {
            return;
        };
        self.go(PlaylistEditScreen::Saving);
        let me = self.clone();
        self.spawn(async move {
            let result = source.delete_playlist(&id).await;
            if result.is_ok() {
                drop_download(&me.shell.core, &*source, &id);
                me.shell.core.announce_playlist_page(&id, None);
            }
            if !me.current(run) {
                return;
            }
            match result {
                Ok(()) => me.succeeded(me.tr().t("Playlist gelöscht.")),
                Err(error) => me.failed(&error),
            }
        });
    }
}
