//! Local, read-only snapshots for the existing Tickets view.

use std::path::{Path, PathBuf};

use serde::Serialize;

use super::{Discovery, Event, Item, WorkItems, check};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    context: String,
    items: Vec<Row>,
    detail: Option<Detail>,
    error: Option<String>,
}

#[derive(Serialize)]
struct Row {
    id: String,
    key: Option<String>,
    title: Option<String>,
    kind: Option<String>,
    divergent: bool,
    locations: Vec<Location>,
}

#[derive(Serialize)]
struct Location {
    reference: String,
    tip: String,
    error: Option<String>,
}

#[derive(Serialize)]
struct Detail {
    id: String,
    definition: Option<Item>,
    events: Vec<Event>,
    locations: Vec<Location>,
    error: Option<String>,
}

/// No request may change selection after its checkout has been replaced, even
/// when the new checkout contains the same stable item IDs.
#[derive(Default)]
pub struct Panel {
    root: Option<PathBuf>,
    context: u64,
    snapshot: Option<Snapshot>,
    discovered: Vec<Discovery>,
    store: Option<WorkItems>,
}

impl Panel {
    pub fn observe(&mut self, root: Option<&Path>) {
        if self.root.as_deref() == root {
            return;
        }
        self.root = root.map(Path::to_path_buf);
        self.context = self.context.wrapping_add(1);
        self.snapshot = None;
        self.read(None);
    }

    pub fn snapshot(&self) -> Option<&Snapshot> {
        self.snapshot.as_ref()
    }

    pub fn context(&self) -> String {
        self.context.to_string()
    }

    pub fn open(&mut self, context: &str, id: &str) -> bool {
        let Some(view) = self.snapshot.as_mut().filter(|view| view.context == context) else {
            return false;
        };
        let (Some(store), Some(item)) = (&self.store, self.discovered.iter().find(|item| item.id == id)) else {
            return false;
        };
        view.detail = Some(detail(store, item));
        true
    }

    pub fn refresh(&mut self, context: &str) -> bool {
        let Some(view) = self.snapshot.as_ref().filter(|view| view.context == context) else {
            return false;
        };
        let selected = view.detail.as_ref().map(|detail| detail.id.clone());
        self.read(selected.as_deref());
        true
    }

    pub fn close(&mut self, context: &str) -> bool {
        let Some(view) = self.snapshot.as_mut().filter(|view| view.context == context) else {
            return false;
        };
        view.detail = None;
        true
    }

    fn read(&mut self, id: Option<&str>) {
        self.store = None;
        self.discovered.clear();
        let Some(root) = self.root.as_deref().filter(|root| root.join(".git").exists()) else {
            self.snapshot = None;
            return;
        };
        let mut view = Snapshot {
            context: self.context.to_string(), items: Vec::new(), detail: None, error: None,
        };
        let keep_legacy = self.snapshot.is_none() && root.join(super::migrate::LEGACY_DIR).is_dir();
        let store = WorkItems::open(root).and_then(|store| {
            // Decide from ref names first; no object lookup or lazy fetch is
            // needed to keep the legacy-only view in a partial clone.
            if keep_legacy && !store.has_task_refs()? {
                return Ok(None);
            }
            store.exact_local_reads().map(Some)
        });
        match store {
            Ok(None) => return,
            Ok(Some(store)) => match store.discover() {
                Ok(items) => {
                    view.items = items.iter().map(Row::from).collect();
                    view.detail = id.and_then(|id| items.iter().find(|item| item.id == id))
                        .map(|item| detail(&store, item));
                    self.store = Some(store);
                    self.discovered = items;
                }
                Err(error) => view.error = Some(error.to_string()),
            },
            Err(error) => view.error = Some(error.to_string()),
        }
        self.snapshot = Some(view);
    }
}

fn locations(discovery: &Discovery) -> Vec<Location> {
    discovery.found.iter().map(|found| Location {
        reference: found.ref_name.clone(), tip: found.tip.clone(), error: found.error.clone(),
    }).collect()
}

impl From<&Discovery> for Row {
    fn from(discovery: &Discovery) -> Self {
        let divergent = discovery.divergent();
        let item = (!divergent && discovery.errors().is_empty())
            .then(|| discovery.found.iter().find_map(|found| found.item.as_ref())).flatten();
        Self {
            id: discovery.id.clone(), key: item.and_then(|item| item.key.clone()),
            title: item.map(|item| item.title.clone()), kind: item.map(|item| item.kind.clone()),
            divergent, locations: locations(discovery),
        }
    }
}

fn detail(store: &WorkItems, discovery: &Discovery) -> Detail {
    let mut view = Detail {
        id: discovery.id.clone(), definition: None, events: Vec::new(),
        locations: locations(discovery), error: None,
    };
    if !discovery.divergent() && discovery.errors().is_empty()
        && let Some(found) = discovery.found.first()
    {
        match store.git().is_partial_clone() {
            Ok(false) => {}
            Ok(true) => {
                view.error = Some("reading activity requires a complete local repository, not a partial clone".into());
                return view;
            }
            Err(error) => {
                view.error = Some(error.to_string());
                return view;
            }
        }
        view.definition = found.item.clone();
        match store.events_at(&discovery.id, &found.tip) {
            Ok(mut events) => {
                for event in &mut events {
                    check::label_git_check(event);
                }
                view.events = events;
            }
            Err(error) => view.error = Some(error.to_string()),
        }
    }
    view
}
