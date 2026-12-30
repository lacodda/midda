//! What one picture of a folder says, in one document.
//!
//! The window asks for a page of rows, then another; a script wants the
//! answer once. This is that answer: how the folder was read, what it is all
//! for, and the largest of its entries as deep as was asked - each level cut
//! to the entries worth a line, with what was cut added up beside it, so the
//! figures of a level always come to the figure above it.
//!
//! Sizes are both, always, and on disk decides the order, as everywhere in
//! midda. Times are milliseconds since the Unix epoch. A key is never left
//! out for being unknown - it is `null` - with one exception: an entry deeper
//! than was asked has no `children`, which is not the same as having none.

use std::time::{Duration, SystemTime};

use serde::Serialize;

use crate::consumers::{self, Consumer, story};
use crate::fresh::Index;
use crate::platform::{Space, epoch_millis};
use crate::rules::RuleSet;
use crate::size::{Size, SizeBasis};
use crate::traits::Traits;
use crate::tree::{Kind, NodeId, ROOT, Skipped, Tree};

/// What a report is of, beyond the tree.
#[derive(Debug, Clone, Copy)]
pub struct Asked {
    /// How many entries of each folder to list, the largest first.
    pub top: usize,
    /// How many levels below the root to list.
    pub depth: usize,
    /// The moment the picture is of: what its ages are measured to.
    pub at: SystemTime,
    /// How long it took to read, when it was read now.
    pub took: Option<Duration>,
    /// How full the volume is, when it is here to be asked.
    pub space: Option<Space>,
}

/// One picture of a folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// The moment the picture is of, and when the folder was last read in
    /// full before it.
    pub at: Option<i64>,
    pub read_at: Option<i64>,
    /// Which scanner read it, `walk` or `mft`; why it was the slower one when
    /// the faster gave way; and how long it took.
    pub scanned_by: String,
    pub fallback: Option<String>,
    pub took_ms: Option<u64>,
    /// The volume's size and what is free on it, for a whole volume.
    pub space: Option<VolumeSpace>,
    pub cluster_bytes: Option<u64>,
    /// How many entries are second names for bytes counted elsewhere, and
    /// the bytes not counted twice because of it.
    pub shared_names: u64,
    pub shared_bytes: u64,
    /// What could not be read, and is in no total.
    pub skipped: Vec<Skipped>,
    /// What it is all for, as a paragraph.
    pub story: String,
    /// The same with who holds what, as Markdown: a text of its own
    /// ([`crate::export::markdown`]), and no key of the document.
    #[serde(skip)]
    pub brief: String,
    /// Each consumer that holds anything, the most first.
    pub consumers: Vec<ConsumerShare>,
    /// The folder itself, and the largest of what is in it.
    pub root: Entry,
}

/// How full a volume is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VolumeSpace {
    pub total: u64,
    pub free: u64,
}

/// What one consumer holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConsumerShare {
    pub consumer: Consumer,
    pub label: String,
    pub size: Size,
    /// What of it the rules name as able to go.
    pub frees: Size,
}

/// One entry of the tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub name: String,
    pub path: String,
    pub kind: Kind,
    pub size: Size,
    /// How many entries it is, itself included.
    pub entries: u64,
    /// When anything in it was last written; and when a file in it was last
    /// opened, where the volume keeps that.
    pub modified: Option<i64>,
    pub accessed: Option<i64>,
    /// Why its two sizes differ, when they do, in words.
    pub traits: Vec<&'static str>,
    /// How many names its bytes have on the volume, when that was asked.
    pub names: Option<u32>,
    /// The largest of what is in it; left out below the depth asked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub children: Option<Vec<Entry>>,
    /// What is in it past those listed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub more: Option<More>,
}

/// Entries past the ones listed, added up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct More {
    /// How many of the folder's own entries.
    pub count: u64,
    pub size: Size,
}

impl Report {
    /// What `index` says, with the places and kinds of `rules`. Reads nothing
    /// but the tree: a picture from another computer is reported as one of
    /// this.
    #[must_use]
    pub fn of(index: &Index, rules: &RuleSet, asked: Asked) -> Self {
        let tree = index.tree();
        let survey = rules.survey_at(tree, asked.at);
        let classified = consumers::classify(rules, tree, &survey);
        let summary = classified.summary(tree, SizeBasis::Allocated);
        let space = asked.space.filter(|_| story::is_volume(tree.root_path()));
        let told = story::tell_from(rules, tree, &classified, &summary, space, &[]);
        Self {
            at: epoch_millis(asked.at),
            read_at: epoch_millis(index.scanned_at()),
            scanned_by: tree.scanned_by().to_owned(),
            fallback: tree.fallback().map(str::to_owned),
            took_ms: asked.took.map(|took| u64::try_from(took.as_millis()).unwrap_or(u64::MAX)),
            space: space.map(|space| VolumeSpace {
                total: space.total,
                free: space.free,
            }),
            cluster_bytes: tree.cluster_bytes(),
            shared_names: tree.shared().shared_names,
            shared_bytes: tree.shared().reclaimed.allocated,
            skipped: tree.skipped().to_vec(),
            story: told.text,
            brief: told.brief,
            consumers: summary
                .shares
                .iter()
                .map(|share| ConsumerShare {
                    consumer: share.consumer,
                    label: share.consumer.label().to_owned(),
                    size: share.size,
                    frees: share.frees,
                })
                .collect(),
            root: Entry::of(tree, ROOT, asked.top, asked.depth),
        }
    }
}

impl Entry {
    /// The entry `id` of `tree`, with the `top` largest of what is in it,
    /// `depth` levels down.
    #[must_use]
    pub fn of(tree: &Tree, id: NodeId, top: usize, depth: usize) -> Self {
        let node = tree.node(id);
        let (children, more) = if depth == 0 || !node.is_directory() {
            (None, None)
        } else {
            let ordered = tree.children_by_size(id, SizeBasis::Allocated);
            let (listed, rest) = ordered.split_at(top.min(ordered.len()));
            let mut size = Size::zero();
            for &child in rest {
                size.add(tree.node(child).size);
            }
            (
                Some(listed.iter().map(|&child| Self::of(tree, child, top, depth - 1)).collect()),
                (!rest.is_empty()).then_some(More {
                    count: rest.len() as u64,
                    size,
                }),
            )
        };
        Self {
            name: node.name.clone(),
            path: tree.path_of(id).to_string_lossy().into_owned(),
            kind: node.kind,
            size: node.size,
            entries: node.entries,
            modified: node.subtree_modified.and_then(epoch_millis),
            accessed: node.accessed.and_then(epoch_millis),
            traits: named(node.traits),
            names: node.links,
            children,
            more,
        }
    }
}

/// The traits of an entry by name: a number is for the window, which has the
/// same table, and not for a script that has none.
fn named(traits: Traits) -> Vec<&'static str> {
    [
        (Traits::PLACEHOLDER, "placeholder"),
        (Traits::COMPRESSED, "compressed"),
        (Traits::SPARSE, "sparse"),
        (Traits::LINKED, "linked"),
        (Traits::COUNTED_HERE, "counted-here"),
        (Traits::HOLDS_SHARED, "holds-shared"),
    ]
    .into_iter()
    .filter(|&(one, _)| traits.has(one))
    .map(|(_, name)| name)
    .collect()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::scanner::{Progress, Scanner as _};
    use crate::walk::WalkScanner;

    fn write(path: &Path, bytes: usize) {
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("create");
        std::fs::write(path, vec![b'x'; bytes]).expect("write");
    }

    fn reported(root: &Path, top: usize, depth: usize) -> Report {
        let tree = WalkScanner::new().scan(root, &Progress::new()).expect("scan");
        let at = SystemTime::now();
        Report::of(
            &Index::new(tree, at),
            RuleSet::shipped(),
            Asked {
                top,
                depth,
                at,
                took: None,
                space: None,
            },
        )
    }

    /// Every level listed adds up to the entry it is of.
    fn adds_up(entry: &Entry) {
        let Some(children) = &entry.children else {
            return;
        };
        let mut total = entry.more.map_or_else(Size::zero, |more| more.size);
        for child in children {
            total.add(child.size);
            adds_up(child);
        }
        assert_eq!(total, entry.size, "{}", entry.path);
    }

    #[test]
    fn each_level_lists_the_largest_and_adds_up_to_the_one_above() {
        let dir = tempfile::tempdir().expect("tempdir");
        for (name, bytes) in [("a", 90_000), ("b", 60_000), ("c", 30_000), ("d", 9_000)] {
            write(&dir.path().join(name).join("one.bin"), bytes);
            write(&dir.path().join(name).join("two.bin"), bytes / 3);
            write(&dir.path().join(name).join("three.bin"), bytes / 9);
        }
        let report = reported(dir.path(), 2, 2);
        adds_up(&report.root);
        let children = report.root.children.as_ref().expect("a level");
        assert_eq!(children.iter().map(|child| child.name.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(report.root.more.expect("the rest").count, 2);
        let inside = children[0].children.as_ref().expect("a second level");
        assert_eq!(inside.len(), 2);
        assert!(inside[0].children.is_none(), "a file has nothing inside");

        let shallow = reported(dir.path(), 2, 1);
        let children = shallow.root.children.as_ref().expect("a level");
        assert!(
            children[0].children.is_none() && children[0].more.is_none(),
            "deeper than asked is not said to be empty"
        );
        assert_eq!(shallow.consumers.iter().map(|share| share.size.logical).sum::<u64>(), shallow.root.size.logical);
    }

    #[test]
    fn the_document_keeps_its_names() {
        // Scripts read these: a name changed here is a script broken.
        let dir = tempfile::tempdir().expect("tempdir");
        write(&dir.path().join("a/one.bin"), 10);
        let document = serde_json::to_value(reported(dir.path(), 5, 1)).expect("JSON");
        let keys = |value: &serde_json::Value| {
            let mut keys: Vec<String> = value.as_object().expect("an object").keys().cloned().collect();
            keys.sort();
            keys.join(" ")
        };
        assert_eq!(
            keys(&document),
            "at clusterBytes consumers fallback readAt root scannedBy sharedBytes sharedNames skipped space story tookMs"
        );
        assert_eq!(keys(&document["root"]), "accessed children entries kind modified name names path size traits");
        assert_eq!(keys(&document["root"]["size"]), "allocated logical");
        assert_eq!(keys(&document["consumers"][0]), "consumer frees label size");
        assert_eq!(document["root"]["children"][0]["kind"], "directory");
    }
}
