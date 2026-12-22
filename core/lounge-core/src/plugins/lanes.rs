//! What waits on a plugin's answer, done in turn on a thread of its own, so a plugin waiting on
//! its server holds up no other plugin.

use super::SearchFor;
use crate::Inner;
use parking_lot::Mutex;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

/// The kinds of call a plugin takes one at a time. One of a kind does not wait on another kind.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Lane {
    Press,
    Sheet,
    /// Only an asker's newest search is worth asking, so one still waiting makes way for the next.
    Search(SearchFor),
}

type Call = Box<dyn FnOnce(&Arc<Inner>) + Send>;

/// The calls waiting in each lane that has a thread at work.
#[derive(Default)]
pub(super) struct Lanes(Mutex<HashMap<(Lane, String), VecDeque<Call>>>);

/// Makes `call` once the plugin's earlier calls of this kind are done, and at once when there are none.
pub(super) fn in_turn(inner: &Arc<Inner>, lane: Lane, plugin: &str, call: impl FnOnce(&Arc<Inner>) + Send + 'static) {
    let key = (lane, plugin.to_string());
    {
        let mut lanes = inner.plugins.lanes.0.lock();
        if let Some(waiting) = lanes.get_mut(&key) {
            if matches!(lane, Lane::Search(_)) {
                waiting.clear();
            }
            waiting.push_back(Box::new(call));
            return;
        }
        lanes.insert(key.clone(), VecDeque::from([Box::new(call) as Call]));
    }
    let (own, named) = (Arc::clone(inner), key.clone());
    let work = move || {
        while let Some(call) = next(&own.plugins.lanes, &named) {
            crate::guarded("a plugin call", || call(&own));
        }
    };
    if std::thread::Builder::new().name("lounge-plugin-lane".into()).spawn(work).is_err() {
        inner.plugins.lanes.0.lock().remove(&key);
    }
}

/// The next call in a lane. An empty lane is closed, so the call after that starts a new thread.
fn next(lanes: &Lanes, key: &(Lane, String)) -> Option<Call> {
    let mut lanes = lanes.0.lock();
    let call = lanes.get_mut(key).and_then(VecDeque::pop_front);
    if call.is_none() {
        lanes.remove(key);
    }
    call
}
