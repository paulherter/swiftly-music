//! The grounds of the pages: which cover each is made from, the maths off the window's thread, and the few rooms on the picture
//! page the finished ones are kept in.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use swiftly_images::{ImageLoader, Priority, Slot, Url};
use swiftly_ui::Cx;
use swiftly_ui::cx::{ImageId, ImageSlot};

use crate::cover_ground::{self, Cover};
use crate::net::MusicTransport;
use crate::wire::Wake;

/// How many finished grounds are kept.
const KEPT: usize = 8;
/// The covers are asked for in this size.
const EDGE: u32 = 600;

/// The covers a ground is made from: one, or a mosaic's four.
pub(crate) type Covers = Vec<String>;

/// See the module.
pub(crate) struct Grounds {
    rooms: Vec<(ImageSlot, Option<Covers>, u64)>,
    /// The finished pixels, put here by the workers. `None`: there is no ground to be had.
    done: Arc<Mutex<HashMap<Covers, Option<Vec<u8>>>>>,
    asked: Vec<Covers>,
    handle: tokio::runtime::Handle,
    wake: Wake,
    clock: u64,
    waiting: bool,
}

impl Grounds {
    /// Takes its rooms now, while the picture page is still empty.
    pub(crate) fn new(cx: &Cx, handle: tokio::runtime::Handle, wake: Wake) -> Self {
        let (w, h) = (cover_ground::WIDTH as u32, cover_ground::HEIGHT as u32);
        let mut images = cx.images.borrow_mut();
        let rooms = (0..KEPT)
            .map_while(|_| images.reserve(w, h))
            .map(|slot| (slot, None, 0))
            .collect();
        Self {
            rooms,
            done: Arc::default(),
            asked: Vec::new(),
            handle,
            wake,
            clock: 0,
            waiting: false,
        }
    }

    /// Before the grounds of a frame are asked for.
    pub(crate) fn begin(&mut self) {
        self.waiting = false;
    }

    /// The server answers again: covers that did not come are asked for once more.
    pub(crate) fn server_back(&mut self) {
        self.done
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|_, made| made.is_some());
    }

    /// Whether a ground of the last frame is still being made.
    pub(crate) fn waiting(&self) -> bool {
        self.waiting
    }

    /// The ground of these covers, once it is there.
    pub(crate) fn of(
        &mut self,
        covers: &Covers,
        cx: &Cx,
        loader: &ImageLoader<MusicTransport>,
    ) -> Option<ImageId> {
        self.clock += 1;
        let clock = self.clock;
        if let Some((slot, _, used)) = self
            .rooms
            .iter_mut()
            .find(|(_, of, _)| of.as_ref() == Some(covers))
        {
            *used = clock;
            return Some(slot.id);
        }
        let made = self
            .done
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_mut(covers)
            .map(Option::take);
        match made {
            Some(Some(pixels)) => self.keep(covers, &pixels, cx),
            // It could not be made.
            Some(None) => {
                self.asked.retain(|c| c != covers);
                None
            }
            None => {
                self.make(covers, loader);
                None
            }
        }
    }

    fn keep(&mut self, covers: &Covers, pixels: &[u8], cx: &Cx) -> Option<ImageId> {
        self.done
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(covers);
        self.asked.retain(|c| c != covers);
        let (slot, of, used) = self.rooms.iter_mut().min_by_key(|(_, _, used)| *used)?;
        let (w, h) = (cover_ground::WIDTH as u32, cover_ground::HEIGHT as u32);
        if !cx.images.borrow_mut().rewrite(slot, w, h, pixels) {
            return None;
        }
        *of = Some(covers.clone());
        *used = self.clock;
        Some(slot.id)
    }

    /// Starts the maths once every cover is loaded.
    fn make(&mut self, covers: &Covers, loader: &ImageLoader<MusicTransport>) {
        if self.asked.contains(covers) {
            self.waiting = true;
            return;
        }
        let mut pictures = Vec::with_capacity(covers.len());
        for address in covers {
            let Ok(url) = Url::parse(address) else {
                return self.none(covers);
            };
            match loader.request(&url, EDGE, Priority::Visible) {
                Slot::Ready(p) => pictures.push(p),
                Slot::Loading => {
                    self.waiting = true;
                    return;
                }
                Slot::Failed(_) => return self.none(covers),
            }
        }
        self.waiting = true;
        self.asked.push(covers.clone());
        let (done, wake, key) = (
            Arc::clone(&self.done),
            Arc::clone(&self.wake),
            covers.clone(),
        );
        drop(self.handle.spawn_blocking(move || {
            let covers: Vec<Cover<'_>> = pictures
                .iter()
                .map(|p| Cover {
                    rgba: &p.rgba,
                    width: p.width as usize,
                    height: p.height as usize,
                })
                .collect();
            let made = cover_ground::bake(&covers);
            done.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(key, made);
            wake();
        }));
    }

    fn none(&self, covers: &Covers) {
        self.done
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(covers.clone(), None);
    }
}
