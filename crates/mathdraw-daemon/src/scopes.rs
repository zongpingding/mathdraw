use crate::cache::DaemonCache;
use crate::protocol::EngineError;
use mathdraw_core::GeomHandle;
use std::collections::{HashMap, HashSet};

#[derive(Default)]
struct Scope {
    pins: HashSet<GeomHandle>,
    by_lease: HashMap<GeomHandle, GeomHandle>,
    by_resource: HashMap<GeomHandle, GeomHandle>,
}

/// Wire leases are distinct from cache identities. A new cache hit cannot
/// revive an expired lease, even on the same connection.
pub(crate) struct PinStack(Vec<Scope>);

impl PinStack {
    pub(crate) fn new() -> Self {
        Self(vec![Scope::default()])
    }

    pub(crate) fn counts(&self) -> (usize, usize) {
        (self.0[0].pins.len(), self.0.iter().skip(1).map(|s| s.pins.len()).sum())
    }

    pub(crate) fn push(&mut self) {
        self.0.push(Scope::default());
    }

    pub(crate) fn top_mut(&mut self) -> &mut HashSet<GeomHandle> {
        &mut self.0.last_mut().expect("session scope").pins
    }

    pub(crate) fn resolve(&self, lease: GeomHandle) -> Result<GeomHandle, EngineError> {
        self.0
            .iter()
            .rev()
            .find_map(|s| s.by_lease.get(&lease).copied())
            .ok_or_else(|| EngineError::new("INVALID_HANDLE", format!("unknown or expired resource {}", lease.0)))
    }

    pub(crate) fn issue(&mut self, resource: GeomHandle, cache: &mut DaemonCache) -> GeomHandle {
        let scope = self.0.last_mut().expect("session scope");
        cache.pin_handle(resource, &mut scope.pins);
        let lease = *scope.by_resource.entry(resource).or_insert_with(|| cache.fresh_id());
        scope.by_lease.insert(lease, resource);
        lease
    }

    pub(crate) fn pop(&mut self, cache: &mut DaemonCache, transfer: &[GeomHandle]) -> Result<(), EngineError> {
        if self.0.len() == 1 {
            return Err(EngineError::new("INVALID_SCOPE", "no active lexical scope to end"));
        }
        let validation = transfer.iter().try_for_each(|&lease| self.resolve(lease).map(|_| ()));
        let mut inner = self.0.pop().expect("inner scope");
        if validation.is_ok() {
            let parent = self.0.last_mut().expect("parent scope");
            for lease in transfer {
                // Ancestor leases already survive this scope.
                let Some(resource) = inner.by_lease.remove(lease) else { continue };
                cache.pin_handle(resource, &mut parent.pins);
                parent.by_lease.insert(*lease, resource);
                parent.by_resource.entry(resource).or_insert(*lease);
            }
        }
        cache.unpin_session(&mut inner.pins);
        validation
    }

    pub(crate) fn release_all(&mut self, cache: &mut DaemonCache) {
        for mut scope in self.0.drain(..).rev() {
            cache.unpin_session(&mut scope.pins);
        }
        self.0.push(Scope::default());
    }
}
