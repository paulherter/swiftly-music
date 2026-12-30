//! The covers that were stored with the downloads stand in where a picture cannot be loaded: no network, or a server that is
//! away (`ImageCache.standIn`).

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};

use swiftly_images::DiskCache;
use swiftly_net::{ErrorKind, HttpRequest, HttpResponse, Method, Url};

/// Where the stored cover for the picture at an address lies.
type Find = dyn Fn(&str) -> Option<PathBuf> + Send + Sync;

/// The stored covers of whoever is signed in, shared by the transport and the picture cache.
#[derive(Clone, Default)]
pub struct StoredCovers {
    find: Arc<RwLock<Option<Arc<Find>>>>,
    /// The addresses whose last answer was a stored cover.
    stood: Arc<Mutex<HashSet<String>>>,
}

fn held(set: &Mutex<HashSet<String>>) -> MutexGuard<'_, HashSet<String>> {
    set.lock().unwrap_or_else(PoisonError::into_inner)
}

impl StoredCovers {
    /// From now on `find` knows where they lie.
    pub fn found_by(&self, find: impl Fn(&str) -> Option<PathBuf> + Send + Sync + 'static) {
        *self.find.write().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(find));
    }

    /// The address, when `request` asks for a picture.
    pub fn picture(request: &HttpRequest) -> Option<Url> {
        let wants = request.method == Method::Get && request.header("Accept") == Some("image/*");
        wants.then(|| request.url.clone())
    }

    /// The answer for the picture at `url`: the server's own where there is one, else the stored cover.
    pub fn or_stored(
        &self,
        url: &Url,
        answer: Result<HttpResponse, ErrorKind>,
    ) -> Result<HttpResponse, ErrorKind> {
        // Only a server that is away: one that says there is no such picture is right.
        let away = answer.as_ref().map_or(true, |r| r.status >= 500);
        let stored = if away { self.read(url) } else { None };
        let Some(body) = stored else {
            held(&self.stood).remove(url.as_str());
            return answer;
        };
        held(&self.stood).insert(url.as_str().to_owned());
        Ok(HttpResponse {
            status: 200,
            headers: Vec::new(),
            body,
            url: Some(url.clone()),
            elsewhere: false,
        })
    }

    fn read(&self, url: &Url) -> Option<Vec<u8>> {
        let find = self
            .find
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()?;
        let bytes = std::fs::read(find(url.as_str())?).ok()?;
        (!bytes.is_empty()).then_some(bytes)
    }

    fn stands_at(&self, url: &Url) -> bool {
        held(&self.stood).contains(url.as_str())
    }
}

/// The picture cache on the disk without the stored covers: the next start asks the server again.
pub struct ServerPictures {
    disk: Arc<dyn DiskCache>,
    covers: StoredCovers,
    /// The names in the cache that belong to a stored cover now.
    skipped: Mutex<HashSet<String>>,
}

impl ServerPictures {
    /// `disk`, which only keeps what a server sent.
    pub fn new(disk: Arc<dyn DiskCache>, covers: StoredCovers) -> Self {
        Self {
            disk,
            covers,
            skipped: Mutex::default(),
        }
    }
}

impl DiskCache for ServerPictures {
    fn read(&self, name: &str) -> Option<Vec<u8>> {
        self.disk.read(name)
    }

    fn write(&self, data: &[u8], name: &str) {
        if !held(&self.skipped).contains(name) {
            self.disk.write(data, name);
        }
    }

    fn clean_up(&self) -> usize {
        self.disk.clean_up()
    }

    // The loader names the address right before it writes the picture.
    fn note(&self, name: &str, url: &Url) {
        if self.covers.stands_at(url) {
            held(&self.skipped).insert(name.to_owned());
        } else {
            held(&self.skipped).remove(name);
            self.disk.note(name, url);
        }
    }
}
