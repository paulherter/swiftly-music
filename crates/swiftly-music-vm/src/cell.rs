//! The snapshot cell every page view model keeps: the current view, replaced only when it changed,
//! and the bell that rings then.

use std::sync::{Arc, Mutex, PoisonError};

use swiftly_runtime::bell::{Bell, Changed};

/// One part of a view model: an `Arc` snapshot and its bell.
pub(crate) struct Cell<V> {
    view: Mutex<Arc<V>>,
    bell: Arc<Bell>,
}

impl<V: PartialEq> Cell<V> {
    pub(crate) fn new(view: V) -> Self {
        Self {
            view: Mutex::new(Arc::new(view)),
            bell: Bell::new(),
        }
    }

    /// The current snapshot.
    pub(crate) fn get(&self) -> Arc<V> {
        Arc::clone(&self.view.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Stores `view` and rings the bell when it differs from the current one. Callers build and
    /// store under their own lock, so two threads cannot store the older build last.
    pub(crate) fn put(&self, view: V) {
        self.put_or_ring(view, false);
    }

    /// Like [`put`](Self::put); with `ring` the bell also rings for an equal view, because something
    /// beside the view waits for the observer.
    pub(crate) fn put_or_ring(&self, view: V, ring: bool) {
        let mut guard = self.view.lock().unwrap_or_else(PoisonError::into_inner);
        let new = **guard != view;
        if new {
            *guard = Arc::new(view);
        }
        drop(guard);
        if new || ring {
            self.bell.bump(&[0]);
        }
    }

    pub(crate) fn version(&self) -> u64 {
        self.bell.version()
    }

    pub(crate) fn changed(&self, seen: u64) -> Changed {
        self.bell.changed(seen)
    }

    /// Whether somebody waits for the next change: the app shows the page.
    pub(crate) fn watched(&self) -> bool {
        self.bell.waiting() > 0
    }
}
