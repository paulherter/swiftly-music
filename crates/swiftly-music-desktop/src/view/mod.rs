//! The drawn window: pure functions from what is [`Shown`] to nodes. What a click does stands beside the node that takes it
//! ([`Taps`]), so the desk never parses keys.

pub(crate) mod album;
pub(crate) mod artist;
pub(crate) mod detail;
pub(crate) mod dialog;
pub(crate) mod downloaded;
pub(crate) mod genre_look;
pub(crate) mod kit;
pub(crate) mod lists;
pub(crate) mod marks;
pub(crate) mod menu;
pub(crate) mod outside;
pub(crate) mod page;
pub(crate) mod people;
pub(crate) mod player_bar;
pub(crate) mod requests;
pub(crate) mod search;
pub(crate) mod settings;
pub(crate) mod side;
pub(crate) mod sidebar;
pub(crate) mod sign_in;
pub(crate) mod song_row;
pub(crate) mod start;
pub(crate) mod states;
#[cfg(feature = "share")]
pub(crate) mod support;
pub(crate) mod tile;
pub(crate) mod top_row;
pub(crate) mod tracks;
pub(crate) mod waves;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use swiftly_design::tokens_generated::color as tone;
use swiftly_desktop::look_glow::Glow;
use swiftly_layout::Alignment;
use swiftly_music::model::{ArtistRef, CollectionRef};
use swiftly_music::offline::DownloadState;
use swiftly_music_vm as vm;
use swiftly_ui::cx::ImageId;
use swiftly_ui::field::FieldView;
use swiftly_ui::{Env, Node, Paint, ScopeSpec};

use crate::connect::Elsewhere;
use crate::metric::{self, Layout};
use crate::nav::{Place, Route};
use dialog::DialogShown;
use kit::Kit;
use outside::ArrivalShown;
use page::PageShown;
use side::{Pane, SideShown};

/// The scroll view of whichever page is in front.
pub(crate) const SCROLL: &str = "page-scroll";

/// An intent for the page in front, of its own kind.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum PageIntent {
    Album(vm::AlbumIntent),
    Tracks(vm::TrackListIntent),
    Artist(vm::ArtistIntent),
    Genre(vm::GenreIntent),
    Rail(vm::RailListIntent),
    Library(vm::LibraryIntent),
    Search(vm::SearchIntent),
    Downloaded(vm::DownloadedIntent),
}

/// A song of the page in front: its place in the list, or its id where the page goes by ids.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SongRef {
    Index(usize),
    Id(String),
}

impl SongRef {
    fn name(&self) -> String {
        match self {
            Self::Index(i) => i.to_string(),
            Self::Id(id) => id.clone(),
        }
    }

    /// The key of its row.
    pub(crate) fn key(&self) -> String {
        format!("song:{}", self.name())
    }

    /// The key of its "…".
    pub(crate) fn more_key(&self) -> String {
        format!("song-more:{}", self.name())
    }
}

/// What a click asks for.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Do {
    Choose(Place),
    /// Shows or hides the typed password.
    Eye,
    Open(Route),
    Back,
    /// Plays the whole collection of a tile.
    PlayCollection(CollectionRef),
    /// A page from the sidebar: it takes the place of every open one.
    Show(Route),
    /// The page in front.
    Page(PageIntent),
    /// The page in front starts to play something.
    PagePlay(PageIntent),
    /// "Mehr" of the page.
    PageMenu,
    /// "…" of a song.
    SongMenu(SongRef),
    /// The artists a line names: the one, or a menu of them under the node with this key.
    Artists(Vec<ArtistRef>, String),
    /// The order of the library.
    SortMenu,
    /// The music library that is shown.
    LibraryMenu,
    /// The sidebar's own library.
    Shelf(vm::LibraryIntent),
    /// The orders of the sidebar's own library.
    ShelfSort,
    /// Asks for the name of a new playlist.
    NewPlaylist,
    /// Asks for another name of the playlist in front.
    Rename,
    /// Asks before the playlist in front is deleted.
    AskDelete,
    /// Takes a song out of the playlist in front, with a way back.
    RemoveSong(usize),
    /// Puts songs back into that playlist while it is in front: the row each stood on and its id, as they were taken out.
    PutBack(Route, Vec<(u32, String)>),
    Edit(vm::PlaylistEditIntent),
    /// The plus of a marked song: the playlists, and what takes it out of Lieblingssongs again.
    Marked {
        id: String,
        out: Box<Do>,
    },
    /// Takes the song of the open list of playlists out of Lieblingssongs.
    Unmark,
    /// The download of a song, an album or a playlist: loads, stops, or asks before it goes.
    Download {
        state: DownloadState,
        load: Box<Do>,
        remove: Box<Do>,
    },
    /// The download manager itself.
    Downloads(vm::SmartDownloadsIntent),
    /// The right click on an album, a playlist or an artist.
    TileMenu(Box<tile::Offer>),
    /// What such a menu does with the whole of it.
    Collect(CollectionRef, vm::CollectionAction),
    /// An artist plays without the page, from the top or shuffled.
    PlayArtist {
        id: String,
        shuffled: bool,
    },
    /// Asks for another name of a playlist that has no page open.
    RenameThat {
        id: String,
        name: String,
    },
    /// The right click on a tile of the songs on this computer, by the key of its row.
    StoredMenu(String),
    /// The button of the small window.
    Answer,
    /// Escape, "Abbrechen", a click beside the small window.
    CloseDialog,
    /// The button of the note.
    NoteAction,
    /// Asks for music the library lacks, or something else about the requests.
    Requests(vm::RequestsIntent),
    /// The list of "Anfragen": the ones that wait for a decision, or the own ones.
    Decides(bool),
    /// Asks before a request is declined, and for the reason.
    AskDecline {
        id: String,
        title: String,
        button: String,
    },
    /// The card about music that arrived goes; `then` is what its button does.
    ArrivalSeen {
        key: String,
        then: Option<Box<Do>>,
    },
    /// "Mehr" and "Weniger" of an artist's text.
    AboutMore,
    /// A web address.
    Link(String),
    /// A word searched before.
    Recent(String),
    Player(vm::PlayerIntent),
    /// "…" of the floating player.
    PlayerMenu,
    /// "Abspielen auf".
    Devices,
    /// The music goes on on this device.
    PlayOn(String),
    /// The music comes back to this computer.
    PlayHere,
    /// The queue another device left on the server goes on here.
    TakeOverQueue,
    /// Looks for the devices once more.
    DevicesAgain,
    /// The song in the bar: its album.
    PlayingAlbum,
    /// A button of the player that opens, changes or closes the column on the right.
    Pane(Pane),
    /// The song in the capsule: the column as it was last.
    LastPane,
    /// A click beside the column that lies over the page.
    ClosePane,
    /// Lays the folded sidebar over the page, or takes it away.
    Sidebar(bool),
    /// A line of the lyrics: the song goes on from there.
    Lyric(usize),
    /// The right click on a song of the queue, by its entry.
    QueueMenu(u64),
    /// The song moves this many places in the queue.
    QueueStep(u64, isize),
    /// The choices of the sleep timer.
    SleepMenu,
    Mute,
    /// A slider: the desk follows the pointer itself.
    Slide,
    StartAgain,
    StartRefresh,
    /// "Erneut versuchen" over content that is still there: what it asks for, and a ring until the server has answered.
    TryAgain(Box<Do>),
    /// The sign-in has run out: to its password.
    SignInAgain,
    /// The card about that goes.
    CloseExpired,
    Field(Field),
    ClearSearch,
    SignIn(SignInDo),
    Settings(settings::SettingsDo),
    /// The support window and the ways to it.
    #[cfg(feature = "share")]
    Support(support::SupportDo),
    /// The menu under the profile picture opens or closes.
    People(bool),
    /// The bands of the equalizer, from the menu of the player.
    EqualizerMenu,
    /// Nothing: the surface only keeps clicks from what lies under it.
    Hold,
}

/// The buttons of the sign-in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SignInDo {
    Go,
    /// One page back.
    Back,
    /// The tile of a service; `None`: straight to the address.
    Service(Option<vm::MusicService>),
    /// Somebody of "Wer hört?".
    Person(String),
    /// "Andere Person".
    SomeoneElse,
    /// "Anderes Konto": not the one that ran out, the whole sign-in from its first page.
    OtherAccount,
    ChangeAddress,
    /// A Quick Connect code, the first or a new one.
    QuickConnect,
    /// From the code back to name and password.
    NameAndPassword,
    CopyCode,
    /// "Erweitert": the own headers, open or closed.
    Advanced,
    AddHeader,
    DropHeader(String),
}

/// A text field of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    Search,
    Address,
    Name,
    Password,
    /// The small window that asks for a name.
    Question,
    /// The code another device shows.
    Code,
    HeaderName,
    HeaderValue,
}

impl Field {
    /// The key of its node.
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Search => "field-search",
            Self::Address => "field-address",
            Self::Name => "field-name",
            Self::Password => "field-password",
            Self::Question => "field-question",
            Self::Code => "field-code",
            Self::HeaderName => "field-header-name",
            Self::HeaderValue => "field-header-value",
        }
    }
}

/// The time line of the player, rounded to what can be seen, so that the window is built only when a digit or a pixel moves.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(crate) struct Clock {
    pub elapsed: u32,
    pub total: Option<u32>,
    /// The played share in thousandths.
    pub share: u16,
}

/// A song under the hand, on its way to another place of its playlist.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Held {
    pub from: usize,
    /// It would go in front of this row.
    pub gap: usize,
    /// The pointer, from the list's upper left corner.
    pub x: i16,
    /// The held row's top.
    pub y: i32,
}

impl Held {
    /// Whether letting go here changes anything.
    pub(crate) fn moves(self) -> bool {
        self.gap != self.from && self.gap != self.from + 1
    }
}

/// What lies behind the page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Ground {
    Plain,
    /// The light of a page without a head; it goes up with the page.
    Glow(Glow),
    /// The ground made from a cover, and a name that tells it from the one before.
    Cover(ImageId, u64),
    /// The green of Lieblingssongs.
    Heart,
}

/// The signed-in window.
#[derive(Clone, PartialEq)]
pub(crate) struct MainShown {
    pub marked: Option<Place>,
    pub front: Option<Route>,
    pub back: bool,
    pub rails: Arc<vm::RailsPart>,
    pub status: Arc<vm::StartStatus>,
    pub page: PageShown,
    /// Tells one page from another, so that a new one comes in and an old one goes.
    pub page_key: String,
    pub held: Option<Held>,
    /// The whole text about an artist stands.
    pub about_open: bool,
    /// The old hits stand under a search that takes its time.
    pub old_hits: bool,
    /// The library of the sidebar.
    pub shelf: Arc<vm::LibraryView>,
    /// The song that is heard, here or on another device.
    pub now: Arc<vm::NowPart>,
    pub elsewhere: Option<Elsewhere>,
    pub volume: vm::VolumePart,
    /// The slider over the loudspeaker is up.
    pub loud: bool,
    /// The volume changes: its number stands over the knob.
    pub louder: bool,
    pub clock: Clock,
    pub ground: Ground,
    /// How far the page has scrolled, for the glow.
    pub scrolled: u16,
    /// The page has left its top: the run-out under the search field is there.
    pub faded: bool,
    /// The loading shapes stand (only after a short wait, then for a moment at least).
    pub shapes: bool,
    pub search: FieldView,
    pub profile: Option<String>,
    /// The name of who is signed in: its first letter stands where there is no picture.
    pub person: String,
    /// The column on the right, while it stands.
    pub side: Option<SideShown>,
    /// The folded sidebar lies over the page.
    pub sidebar_over: bool,
    /// Something is on this computer.
    pub stored: bool,
    /// The server no longer takes the stored sign-in, and whether the card on Start says so.
    pub expired: bool,
    pub expired_card: bool,
    /// This computer has a network.
    pub online: bool,
    /// "Erneut versuchen" waits for the server.
    pub trying: bool,
    /// What the library lacks can be asked for: where every request stands.
    pub asks: Option<Arc<vm::RequestsPart>>,
    /// "Anfragen" shows what waits for a decision.
    pub decides: bool,
    /// Music that was asked for is there.
    pub arrival: Option<ArrivalShown>,
    /// The small window over everything.
    pub dialog: Option<DialogShown>,
    /// The menu under the profile picture.
    pub people: Option<people::PeopleShown>,
    /// The rare hint on Start.
    #[cfg(feature = "share")]
    pub hint: Option<support::HintShown>,
}

impl MainShown {
    /// Whether the list in front is a playlist of the server.
    pub(crate) fn is_playlist(&self) -> bool {
        matches!(self.front, Some(Route::Playlist(_)))
    }
}

/// A short message at the top of the window.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Note {
    pub text: String,
    /// The word of its button.
    pub action: Option<String>,
}

/// The sign-in.
#[derive(Clone, PartialEq)]
pub(crate) struct SignInShown {
    pub view: Arc<vm::SignInView>,
    pub page: crate::sign_in_way::Page,
    /// The service whose mark stands over the page.
    pub service: Option<vm::MusicService>,
    /// Another person for a server that is known.
    pub known: bool,
    /// Who signs in once more.
    pub again: Option<AgainShown>,
    /// The page works on what was asked for.
    pub busy: bool,
    /// The code that stood last: it stays, dimmed, when its time is up.
    pub last_code: String,
    pub address: FieldShown,
    pub name: FieldShown,
    pub password: FieldShown,
    /// "Erweitert", while it is open.
    pub advanced: Option<AdvancedShown>,
}

/// The person whose sign-in has run out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AgainShown {
    pub name: String,
    pub server: String,
    pub image: Option<String>,
}

/// The own headers under the address. Of the kept ones only the names: a value is a secret.
#[derive(Clone, PartialEq)]
pub(crate) struct AdvancedShown {
    pub names: Vec<String>,
    pub name: FieldShown,
    pub value: FieldShown,
    /// Whether the typed one can be added.
    pub ready: bool,
    /// Whether Swiftly sets that header itself.
    pub locked: bool,
}

/// One form field.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FieldShown {
    pub text: String,
    /// The caret and the marked part, while the field has the keyboard.
    pub edit: Option<swiftly_text::Display>,
    /// A password that stands there readable.
    pub bare: bool,
}

/// What the window shows.
#[derive(Clone, PartialEq)]
pub(crate) enum Scene {
    SignIn(Rc<SignInShown>),
    Main(Rc<MainShown>),
}

/// Everything a build depends on.
#[derive(Clone, PartialEq)]
pub(crate) struct Shown {
    pub scene: Scene,
    /// The settings, a window over the app.
    pub place: Option<Rc<settings::PlaceShown>>,
    /// "Swiftly unterstützen", over the app and the settings.
    #[cfg(feature = "share")]
    pub support: Option<Rc<support::SupportShown>>,
    /// Pictures that arrived.
    pub pictures: u64,
    pub toast: Option<Note>,
    /// Counts what changes in the open menu.
    pub menu: u64,
    /// The step of the spinners.
    pub spin: usize,
}

/// The whole window.
pub(crate) fn window(kit: &Kit, shown: &Shown, env: &Env) -> Node {
    let song = matches!(&shown.scene, Scene::Main(m) if m.now.entry.is_some());
    let lay = Layout::of(env.size.w, env.size.h, song);
    let mut layers = vec![Node::rect(kit::ground(), 0.0).key("ground")];
    match &shown.scene {
        Scene::SignIn(s) => layers.push(sign_in::page(kit, s, env)),
        Scene::Main(m) => {
            layers.push(kit::at(main(kit, m, &lay), lay.left(), 0.0).key("page"));
            if !lay.folded {
                layers.push(sidebar::sidebar(kit, m, &lay).key("sidebar"));
            }
            if let Some(side) = &m.side {
                if side.over {
                    layers.push(beside(kit, env, Do::ClosePane));
                }
                layers.push(side::column(kit, m, side, &lay));
            }
            // Over a column that lies on the page: its button closes it again.
            layers.extend(floating(kit, m, &lay));
            if lay.folded && m.sidebar_over {
                layers.push(beside(kit, env, Do::Sidebar(false)));
                layers.push(
                    sidebar::sidebar(kit, m, &lay)
                        // A click between its rows stays in it.
                        .on_tap_silent(kit.on("sidebar-ground", Do::Hold))
                        .offset(0.0, 0.0, swiftly_ui::feel::change())
                        .appear_offset(-metric::SIDEBAR, 0.0)
                        .exit_offset(-metric::SIDEBAR, 0.0)
                        .key("sidebar-over"),
                );
            }
            if let Some(dialog) = &m.dialog {
                // The keyboard stays in it.
                let trap = ScopeSpec::trap(swiftly_ui::components::focus_id("dialog"));
                layers.push(dialog::layer(kit, dialog, env).focus_scope(trap));
            }
            if let Some(people) = &m.people {
                layers.push(people::menu(kit, people, env));
            }
        }
    }
    if let Some(p) = &shown.place {
        // A screen reader stays in the window.
        layers = layers.into_iter().map(Node::a11y_hidden).collect();
        layers.push(settings::page(kit, p, env));
    }
    #[cfg(feature = "share")]
    if let Some(s) = &shown.support {
        layers = layers.into_iter().map(Node::a11y_hidden).collect();
        layers.push(support::window(kit, s, env));
    }
    if let Some(note) = &shown.toast {
        layers.push(swiftly_ui::components::toast_layer(vec![dialog::note(
            kit, note, env,
        )]));
    }
    Node::zstack(Alignment::TOP_LEADING, layers).frame(
        Some(env.size.w),
        Some(env.size.h),
        Alignment::TOP_LEADING,
    )
}

/// The shade beside something that lies over the page: a click there closes it.
fn beside(kit: &Kit, env: &Env, close: Do) -> Node {
    let key = "beside";
    Node::rect(swiftly_ui::components::color(tone::SURFACE_OVERLAY), 0.0)
        .frame(Some(env.size.w), Some(env.size.h), Alignment::CENTER)
        .cursor(swiftly_ui::Cursor::Arrow)
        .on_tap_silent(kit.on(key, close))
        .a11y_label(
            swiftly_ui::a11y::Role::Button,
            swiftly_l10n::tr("Schließen"),
        )
        .reveal_as(key)
}

/// How a new page comes in.
const PAGE_IN: swiftly_ui::Motion = swiftly_ui::Motion::EaseOut(0.12);

fn main(kit: &Kit, m: &Rc<MainShown>, lay: &Layout) -> Node {
    let player = m.now.entry.is_some();
    let clearance = lay.clearance(player);
    let page = match &m.page {
        PageShown::Start => start::page(kit, m, lay, clearance),
        PageShown::Album(v) => album::page(kit, m, v, lay, clearance),
        PageShown::Tracks(v) => tracks::page(kit, m, v, lay, clearance),
        PageShown::Artist(v) => artist::page(kit, m, v, lay, clearance),
        PageShown::Genre(v) => lists::genre(kit, m, v, lay, clearance),
        PageShown::Rail(v) => lists::rail(kit, m, v, lay, clearance),
        PageShown::Library(v) => lists::library(kit, m, v, lay, clearance),
        PageShown::Search(v) => search::page(kit, m, v, lay, clearance),
        PageShown::Downloaded(v) => downloaded::page(kit, m, v, lay, clearance),
        PageShown::Requests(part) => requests::page(kit, m, part, lay, clearance),
        PageShown::Outside(key, part) => {
            outside::page(kit, m, (key.as_str(), part), lay, clearance)
        }
    };
    let page = Node::zstack(Alignment::TOP_LEADING, vec![page])
        .frame(Some(lay.page), Some(lay.height), Alignment::TOP_LEADING)
        // The old page is gone at once: two pages are never seen in each other.
        .appear_after_first_build()
        .appear_from(1.0, 0.0)
        .opacity(1.0, PAGE_IN)
        .key(format!("page:{}", m.page_key).as_str());
    let ground = lay.ground();
    let mut layers = Vec::new();
    let mark = |at: &Rc<Cell<Option<usize>>>, key: &str| {
        Node::fixed(ground, lay.height)
            .paint(Paint::Here(Rc::clone(at)))
            .key(key)
    };
    layers.extend(behind(m, lay));
    layers.push(mark(&kit.page_from, "page-from"));
    layers.push(page);
    layers.push(mark(&kit.page_to, "page-to"));
    layers.push(
        kit::fade(true, metric::TOP_FADE, ground)
            .opacity(if m.faded { 1.0 } else { 0.0 }, swiftly_ui::feel::select())
            .key("top-fade"),
    );
    if player {
        layers.push(
            kit::at(
                kit::fade(false, metric::BOTTOM_FADE, ground),
                0.0,
                lay.height - metric::BOTTOM_FADE,
            )
            .key("bottom-fade"),
        );
    }
    layers.push(kit::at(top_row::row(kit, m, lay), 0.0, metric::ROW_TOP).key("top-row"));
    // The ground runs on behind the column, the page ends before it.
    Node::zstack(Alignment::TOP_LEADING, layers).frame(
        Some(ground),
        Some(lay.height),
        Alignment::TOP_LEADING,
    )
}

/// The player with what is said over it, over the whole window.
fn floating(kit: &Kit, m: &MainShown, lay: &Layout) -> Vec<Node> {
    let player = m.now.entry.is_some();
    let mut layers = Vec::new();
    if let Some(arrival) = &m.arrival {
        let under = if player {
            lay.bar_room() + metric::EDGE
        } else {
            metric::EDGE
        };
        let y = lay.height - under - outside::ARRIVAL_HEIGHT;
        let card = outside::arrival(kit, arrival, lay.width - 2.0 * metric::EDGE).frame(
            Some(lay.width),
            Some(outside::ARRIVAL_HEIGHT),
            Alignment::CENTER,
        );
        layers.push(kit::at(card, 0.0, y).key("arrival-place"));
    }
    if player {
        let (x, y) = (
            ((lay.width - lay.bar_width) / 2.0).round(),
            lay.height - lay.bar_room(),
        );
        layers.push(kit::at(player_bar::bar(kit, m, lay), x, y).key("player"));
        if let Some((slider, dx, dy)) = player_bar::raised(kit, m, lay) {
            layers.push(kit::at(slider, x + dx, y + dy));
        }
    }
    layers
}

/// How the colour of a cover runs out into the dark, over the height of the page (`WideGroundView.run`).
const RUN: [(f32, f32); 5] = [
    (0.0, 0.18),
    (0.2, 0.42),
    (0.48, 0.9),
    (0.62, 1.0),
    (1.0, 1.0),
];

/// The ground of the page. Every one is a surface of its own: the old one goes while the new one comes.
fn behind(m: &MainShown, lay: &Layout) -> Option<Node> {
    let size = (lay.ground(), lay.height);
    let run = || {
        Node::fixed(size.0, size.1).paint(Paint::Stops {
            stops: RUN
                .iter()
                .map(|&(at, dark)| (at, kit::ground().with_alpha(dark)))
                .collect(),
            vertical: true,
            radius: 0.0,
        })
    };
    let (node, key) = match m.ground {
        Ground::Plain => return None,
        Ground::Glow(glow) => (
            swiftly_desktop::look_glow::node(glow, size.0, m.scrolled),
            format!("ground:glow:{:06x}", glow.tone),
        ),
        Ground::Cover(picture, name) => (
            Node::zstack(
                Alignment::TOP_LEADING,
                vec![Node::ramp_image(picture, size.0, size.1), run()],
            ),
            format!("ground:cover:{name:016x}"),
        ),
        Ground::Heart => (
            Node::rect(kit::rgb(kit::HEART[0], 1.0), 0.0)
                .frame(Some(size.0), Some(size.1), Alignment::CENTER)
                .overlay(run(), Alignment::CENTER),
            "ground:heart".to_owned(),
        ),
    };
    Some(node.a11y_hidden().reveal_as(&key))
}
