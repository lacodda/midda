//! The scanned tree: what was found, how big it is, and how old it is.
//!
//! The tree is stored flat — one `Vec<Node>` with parent and child indices —
//! rather than as nested `Box`es. A system volume holds a few million entries,
//! and the difference matters in three places at once: building it costs one
//! allocation per batch instead of one per node, walking it for a treemap is a
//! linear pass over contiguous memory, and an index is `u32` where a pointer is
//! eight bytes and cannot be serialized.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::links::Deduplicated;
use crate::platform::FileIdentity;
use crate::size::{Size, SizeBasis};
use crate::traits::Traits;

/// Where a node sits in the flat arena.
///
/// A `u32` caps a tree at ~4.3 billion entries, which is two orders of
/// magnitude past the largest volume anyone points this at, and halves the
/// memory the index costs against a `usize`.
pub type NodeId = u32;

/// The root of every scan, at index 0.
pub const ROOT: NodeId = 0;

/// The parent of a node that has been taken out of the tree.
///
/// A tree kept up to date removes what was deleted from the volume, but the
/// arena does not shuffle to close the gap: every id the window holds would
/// shift under it. The slot stays, marked with a parent no node can have,
/// until [`Tree::compact`] lays the tree out again.
const DETACHED: NodeId = NodeId::MAX;

/// What a node is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    /// A directory. Its size is the sum of everything beneath it.
    Directory,
    /// A regular file.
    File,
}

/// One entry in the tree.
///
/// Times are optional because a filesystem is allowed to refuse them, and a
/// scanner that invented a timestamp would poison every "what is old" question
/// the later versions are built on.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Node {
    /// The entry's own name, not its path. The path is walked up through
    /// `parent`, so a deep tree does not store its prefix a million times.
    pub name: String,
    /// Which parent this hangs from. The root's parent is itself.
    pub parent: NodeId,
    pub kind: Kind,
    /// For a file, what it takes. For a directory, what everything beneath it
    /// takes.
    pub size: Size,
    /// When this entry itself was last written.
    pub modified: Option<SystemTime>,
    /// The most recent `modified` anywhere in this subtree, this entry
    /// included.
    ///
    /// This is the age of the *layer*, and it is what "abandoned" means later:
    /// a `target/` directory whose own mtime is today because a tool touched it
    /// is still five years old if nothing inside it has changed. A directory's
    /// own mtime cannot answer that; this can, and it costs one `max` per node
    /// during the roll-up rather than a second pass.
    pub subtree_modified: Option<SystemTime>,
    /// When a file was last opened: for a file, its own last access time; for
    /// a directory, the most recent of the files beneath it.
    ///
    /// Only where the volume keeps access times ([`Tree::access_kept`]) - on
    /// most it does not, and a time read there is when the file was made, not
    /// when it was opened. A directory's own access time is never taken: it
    /// moves whenever the directory is listed, a scan of it included, so the
    /// most recent read of anything in it is the only one that says something.
    /// A link is never opened through, and has none.
    ///
    /// Kept beside the age rather than in it: what changed and what was read
    /// are two questions, and the age of a layer is the first (decided
    /// 2026-09-11). A folder untouched for years and opened last week is still
    /// old, and is still somebody's.
    pub accessed: Option<SystemTime>,
    /// How many entries are in this subtree, this one included.
    pub entries: u64,
    /// Children, in [`listing_order`] of their names. Empty for a file.
    ///
    /// Both scanners push children in that order, which is what lets two scans
    /// of one directory — by the walk and by the MFT reader — come back as the
    /// same arena, node for node.
    pub children: Vec<NodeId>,
    /// Why this entry's two sizes differ, when they do — and, after
    /// [`crate::links::count_shared_once`], whether its bytes were counted here
    /// or under another name.
    pub traits: Traits,
    /// How many names this file has on the volume, when the platform said.
    ///
    /// `None` means the question could not be asked, which is not the same as
    /// `Some(1)`: the second is a measurement, the first is a gap, and the
    /// deduplication treats only the measurement as evidence.
    pub links: Option<u32>,
    /// What identifies this file's bytes on its volume, when the platform said.
    ///
    /// The key the deduplication matches names on. Kept on the node rather than
    /// discarded after that pass so a later version can say *where* the other
    /// name is without rescanning — and so a test can show that two unknowns
    /// were never treated as a match.
    pub identity: Option<FileIdentity>,
}

impl Node {
    /// Whether this is a directory.
    #[must_use]
    pub const fn is_directory(&self) -> bool {
        matches!(self.kind, Kind::Directory)
    }

    /// A node with nothing unusual about it: one name, no traits, no identity
    /// asked for.
    ///
    /// The shape every directory has and most scanner fixtures want, so that
    /// adding a field to `Node` does not mean editing a hundred literals.
    #[must_use]
    pub fn new(name: String, parent: NodeId, kind: Kind) -> Self {
        Self {
            name,
            parent,
            kind,
            size: Size::zero(),
            modified: None,
            subtree_modified: None,
            accessed: None,
            entries: 1,
            children: Vec::new(),
            traits: Traits::none(),
            links: None,
            identity: None,
        }
    }
}

/// A scanned tree, flat.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tree {
    /// Where the scan started. Node 0's name is this path's last component; the
    /// rest of it lives here so `path_of` can rebuild an absolute path.
    root: PathBuf,
    nodes: Vec<Node>,
    /// The cluster size of the volume the root sits on, in bytes, when it could
    /// be determined. Kept so a consumer can explain why three thousand tiny
    /// files cost twelve megabytes.
    cluster_bytes: Option<u64>,
    /// Entries the scan could not read, with the reason. A scan of a system
    /// volume always has some — `System Volume Information`, files held open,
    /// another user's profile — and hiding them would make the totals quietly
    /// wrong. See [`Tree::skipped`].
    skipped: Vec<Skipped>,
    /// What the deduplication of shared bytes found, once it has run.
    ///
    /// Kept on the tree because it explains a number the reader can see: a
    /// folder whose contents look larger than the folder is one holding second
    /// names, and without this the tree offers no way to say so.
    shared: Deduplicated,
    /// How many slots of the arena hold nodes taken out of the tree.
    #[serde(skip)]
    detached: usize,
    /// Which scanner read this tree: `"walk"` or `"mft"`, as
    /// [`crate::Scanner::name`] says.
    ///
    /// Kept on the tree because the window says how its numbers were read — a
    /// minute's walk and a two-second MFT read are the same answer arrived at
    /// two ways, and the reader deciding whether to accelerate deserves to know
    /// which one they are looking at.
    scanned_by: String,
    /// Why the scanner that read this is not the one that was asked for, when
    /// it is not.
    ///
    /// The MFT reader can fail where the walk cannot — a volume that is busy, a
    /// record it does not understand — and the scan then falls back rather than
    /// failing. A fallback that said nothing would be a slow scan with no
    /// account of itself.
    fallback: Option<String>,
    /// Whether the volume keeps the time each file was last opened, as the
    /// scanner found when it read this tree: what makes [`Node::accessed`] a
    /// measurement rather than a gap. See [`crate::platform::access_times_kept`].
    access_kept: bool,
}

/// The newer of two times, either of which may be unknown: an unknown one
/// never hides a known one.
fn newer(ours: Option<SystemTime>, theirs: Option<SystemTime>) -> Option<SystemTime> {
    match (ours, theirs) {
        (Some(ours), Some(theirs)) => Some(ours.max(theirs)),
        (ours, theirs) => ours.or(theirs),
    }
}

/// The order children are listed in: by name, ignoring case, then by the name
/// exactly as written.
///
/// A rule of the tree rather than of either scanner, because the node order is
/// load-bearing: [`crate::links::count_shared_once`] gives shared bytes to the
/// first name in it. When that order was whatever `read_dir` returned it was
/// the volume's index order on NTFS and a hash order on ext4, and the MFT
/// reader, which sees no directory index at all, could not have reproduced
/// either. A defined order is one both scanners reach on any filesystem, and
/// one the window can say out loud.
///
/// Case is folded character by character rather than through a lowered copy of
/// each name: a directory of a hundred thousand entries is sorted with no
/// allocation per comparison. The exact-name tie-break keeps the order total on
/// a case-sensitive directory, where `Readme` and `README` are two files.
#[must_use]
pub fn listing_order(a: &str, b: &str) -> Ordering {
    let ignoring_case = a.chars().flat_map(char::to_uppercase).cmp(b.chars().flat_map(char::to_uppercase));
    ignoring_case.then_with(|| a.cmp(b))
}

/// Something the scan could not look at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Skipped {
    pub path: PathBuf,
    /// The reason, already formatted: the error itself does not survive
    /// serialization and the window only ever shows the message.
    pub reason: String,
}

impl Tree {
    /// Starts a tree at `root`. Used by scanners; consumers read.
    #[must_use]
    pub fn new(root: PathBuf, cluster_bytes: Option<u64>) -> Self {
        let name = root
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            // A volume root has no file name — the whole path is the name, and
            // showing an empty row would be a bug on the first screen.
            .unwrap_or_else(|| root.to_string_lossy().into_owned());

        Self {
            nodes: vec![Node::new(name, ROOT, Kind::Directory)],
            root,
            cluster_bytes,
            skipped: Vec::new(),
            shared: Deduplicated::default(),
            detached: 0,
            scanned_by: String::new(),
            fallback: None,
            access_kept: false,
        }
    }

    /// Whether the volume keeps the time each file was last opened: where it
    /// does not, no node has one.
    #[must_use]
    pub const fn access_kept(&self) -> bool {
        self.access_kept
    }

    /// Records whether the volume keeps access times. Called by scanners.
    pub const fn record_access_kept(&mut self, kept: bool) {
        self.access_kept = kept;
    }

    /// Which scanner read this tree. Empty only for a tree built by hand.
    #[must_use]
    pub fn scanned_by(&self) -> &str {
        &self.scanned_by
    }

    /// Why a slower scanner read this tree than the one asked for, when one
    /// did.
    #[must_use]
    pub fn fallback(&self) -> Option<&str> {
        self.fallback.as_deref()
    }

    /// Records which scanner read this tree. Called by scanners.
    pub fn record_scanner(&mut self, name: &str) {
        name.clone_into(&mut self.scanned_by);
    }

    /// Records why the faster scanner gave way. Called by [`crate::scan`].
    pub fn record_fallback(&mut self, reason: String) {
        self.fallback = Some(reason);
    }

    /// Where the scan started.
    #[must_use]
    pub fn root_path(&self) -> &Path {
        &self.root
    }

    /// The cluster size of the volume, when it is known.
    #[must_use]
    pub const fn cluster_bytes(&self) -> Option<u64> {
        self.cluster_bytes
    }

    /// Everything the scan could not read.
    #[must_use]
    pub fn skipped(&self) -> &[Skipped] {
        &self.skipped
    }

    /// Records something the scan could not read.
    pub fn skip(&mut self, path: PathBuf, reason: String) {
        self.skipped.push(Skipped { path, reason });
    }

    /// What the deduplication of shared bytes found.
    ///
    /// Zeroes until [`crate::links::count_shared_once`] has run, and on nearly
    /// every volume zeroes afterwards too.
    #[must_use]
    pub const fn shared(&self) -> Deduplicated {
        self.shared
    }

    /// Records what the deduplication found. Called by scanners.
    pub const fn record_shared(&mut self, shared: Deduplicated) {
        self.shared = shared;
    }

    /// Puts the scan root's own timestamp and identity on node 0.
    ///
    /// The root is the one node a scanner does not push, so it is the one node
    /// whose facts need a door of their own. Without the timestamp an empty
    /// directory would come back undated rather than as old as it is; without
    /// the identity, a saved tree could not tell the folder it describes from
    /// another made since at the same path.
    pub fn stamp_root(&mut self, modified: Option<SystemTime>, identity: Option<FileIdentity>) {
        let root = &mut self.nodes[ROOT as usize];
        root.modified = modified;
        root.subtree_modified = modified;
        root.identity = identity;
    }

    /// How many nodes are in the tree.
    #[must_use]
    pub fn len(&self) -> usize {
        self.nodes.len() - self.detached
    }

    /// Whether the tree holds nothing but its root.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() <= 1
    }

    /// Whether `id` names a node in this tree now.
    ///
    /// An id the window was handed can outlive its node: the file was deleted
    /// while the window looked at it. That is a question with an answer, not a
    /// bug in the caller.
    #[must_use]
    pub fn contains(&self, id: NodeId) -> bool {
        self.nodes.get(id as usize).is_some_and(|node| node.parent != DETACHED)
    }

    /// Reads a node.
    ///
    /// # Panics
    ///
    /// If `id` is not in this tree. Ids come from the tree itself, so this is a
    /// bug in the caller rather than a runtime condition.
    #[must_use]
    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id as usize]
    }

    /// The root node.
    #[must_use]
    pub fn root(&self) -> &Node {
        self.node(ROOT)
    }

    /// Every node, in the order they were added: a parent always precedes its
    /// children, which is what makes a single reverse pass enough to roll sizes
    /// up.
    ///
    /// Fresh from a scan — or after [`Tree::compact`] — the order is also the
    /// listing order level by level, which is what decides who keeps shared
    /// bytes. A tree kept up to date appends what arrives, so between
    /// compactions only the first promise holds.
    pub fn nodes(&self) -> impl Iterator<Item = (NodeId, &Node)> {
        // A tree of four billion nodes is two orders of magnitude past any real
        // volume; the cast cannot lose.
        #[allow(clippy::cast_possible_truncation, reason = "NodeId is u32 and a tree cannot exceed it")]
        self.nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| node.parent != DETACHED)
            .map(|(index, node)| (index as NodeId, node))
    }

    /// The child of `parent` called exactly `name`, if there is one.
    ///
    /// A binary search: children are held in [`listing_order`], which is total.
    #[must_use]
    pub fn child(&self, parent: NodeId, name: &str) -> Option<NodeId> {
        let children = &self.node(parent).children;
        children
            .binary_search_by(|&child| listing_order(&self.node(child).name, name))
            .ok()
            .map(|index| children[index])
    }

    /// How many steps `id` is below the root.
    #[must_use]
    pub fn depth(&self, id: NodeId) -> usize {
        let mut depth = 0;
        let mut at = id;
        while at != ROOT {
            at = self.node(at).parent;
            depth += 1;
        }
        depth
    }

    /// The order a fresh scan would have put two nodes in: the shallower
    /// first, and between equals the one whose path comes first, name by name,
    /// in [`listing_order`].
    ///
    /// It is the arena order of a tree fresh from either scanner, stated
    /// without the arena — which a tree kept up to date no longer has in that
    /// order. The deduplication of shared bytes decides who keeps them by it,
    /// so the same disk charges the same name however its tree got here.
    #[must_use]
    pub fn scan_order(&self, a: NodeId, b: NodeId) -> Ordering {
        let trail = |id: NodeId| {
            let mut trail = Vec::new();
            let mut at = id;
            while at != ROOT {
                trail.push(at);
                at = self.node(at).parent;
            }
            trail.reverse();
            trail
        };
        let (a, b) = (trail(a), trail(b));
        a.len().cmp(&b.len()).then_with(|| {
            a.iter()
                .zip(&b)
                .map(|(&x, &y)| listing_order(&self.node(x).name, &self.node(y).name))
                .find(|order| order.is_ne())
                .unwrap_or(Ordering::Equal)
        })
    }

    /// Puts `node` under `parent`, in its place in the listing order, and
    /// returns its id.
    ///
    /// The door a tree kept up to date adds a file through. The node goes at
    /// the end of the arena — after its parent, as every node is — and into
    /// the middle of the listing. The totals above it are the caller's to
    /// bring up to date, with [`Tree::refresh`].
    ///
    /// # Panics
    ///
    /// If `parent` is not in the tree, or the tree already holds `u32::MAX`
    /// nodes.
    pub fn insert(&mut self, parent: NodeId, node: Node) -> NodeId {
        assert!(self.contains(parent), "a node is inserted under a node in the tree");
        let id = NodeId::try_from(self.nodes.len()).expect("a tree of more than u32::MAX entries");
        let at = self.listing_position(parent, &node.name);
        self.nodes.push(Node { parent, ..node });
        self.nodes[parent as usize].children.insert(at, id);
        id
    }

    /// Where a child called `name` goes among the children of `parent`.
    fn listing_position(&self, parent: NodeId, name: &str) -> usize {
        let children = &self.nodes[parent as usize].children;
        children.partition_point(|&child| listing_order(&self.nodes[child as usize].name, name).is_lt())
    }

    /// Puts a whole tree read elsewhere under `parent`, as one child, and
    /// returns the id its root now has.
    ///
    /// For a folder that appeared on the volume: it is read with
    /// [`crate::walk::read`] into a tree of its own and hung here whole. What
    /// that read could not open is carried over with it.
    ///
    /// # Panics
    ///
    /// If `parent` is not in the tree, or the two together exceed `u32::MAX`
    /// nodes.
    pub fn graft(&mut self, parent: NodeId, branch: Self) -> NodeId {
        assert!(self.contains(parent), "a branch is grafted onto a node in the tree");
        let offset = NodeId::try_from(self.nodes.len()).expect("a tree of more than u32::MAX entries");
        let at = self.listing_position(parent, &branch.root().name);
        assert!(
            NodeId::try_from(self.nodes.len() + branch.nodes.len()).is_ok(),
            "a tree of more than u32::MAX entries"
        );

        for (index, mut node) in branch.nodes.into_iter().enumerate() {
            node.parent = if index == ROOT as usize { parent } else { node.parent + offset };
            for child in &mut node.children {
                *child += offset;
            }
            self.nodes.push(node);
        }
        self.detached += branch.detached;
        self.skipped.extend(branch.skipped);
        self.nodes[parent as usize].children.insert(at, offset);
        offset
    }

    /// Takes `id` and everything beneath it out of the tree.
    ///
    /// The slots stay in the arena, marked, so no other id moves; their names
    /// and child lists are let go, which is most of what a node costs. What
    /// the scan could not read under it goes too — it is no longer there to
    /// be unread. The totals above are the caller's to bring up to date, with
    /// [`Tree::refresh`].
    ///
    /// # Panics
    ///
    /// If `id` is the root, which a tree cannot be without.
    pub fn detach(&mut self, id: NodeId) {
        assert_ne!(id, ROOT, "the root is what the tree is of");
        if !self.contains(id) {
            return;
        }
        let path = self.path_of(id);
        self.skipped.retain(|skipped| !skipped.path.starts_with(&path));

        let parent = self.nodes[id as usize].parent;
        self.nodes[parent as usize].children.retain(|&child| child != id);

        let mut stack = vec![id];
        while let Some(at) = stack.pop() {
            let node = &mut self.nodes[at as usize];
            stack.append(&mut node.children);
            node.parent = DETACHED;
            node.name = String::new();
            node.identity = None;
            self.detached += 1;
        }
    }

    /// Brings the totals of `touched` and of everything above them up to date.
    ///
    /// What [`Tree::roll_up`] works out for a whole tree, worked out again
    /// only where something changed: each touched node and its ancestors,
    /// deepest first, each recomputed from its children rather than nudged by
    /// a difference — a total that drifted once would stay wrong for as long
    /// as the window stayed open. A file's totals are its own; a directory's
    /// are what is under it.
    pub fn refresh(&mut self, touched: impl IntoIterator<Item = NodeId>) {
        let mut seen = std::collections::HashSet::new();
        let mut order = Vec::new();
        for id in touched {
            let mut at = id;
            loop {
                if !self.contains(at) || !seen.insert(at) {
                    break;
                }
                order.push((self.depth(at), at));
                if at == ROOT {
                    break;
                }
                at = self.nodes[at as usize].parent;
            }
        }
        order.sort_unstable_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));

        for (_, id) in order {
            let node = &self.nodes[id as usize];
            if !node.is_directory() {
                let node = &mut self.nodes[id as usize];
                node.entries = 1;
                node.subtree_modified = node.modified;
                continue;
            }
            let mut size = Size::zero();
            let mut entries = 1_u64;
            let mut subtree_modified = node.modified;
            // A folder's own access time is never its own: see `Node::accessed`.
            let mut accessed = None;
            let mut holds_shared = false;
            for &child in &node.children {
                let child = &self.nodes[child as usize];
                size.add(child.size);
                entries = entries.saturating_add(child.entries);
                subtree_modified = newer(subtree_modified, child.subtree_modified);
                accessed = newer(accessed, child.accessed);
                holds_shared |= child.traits.has(Traits::LINKED) || child.traits.has(Traits::HOLDS_SHARED);
            }
            let node = &mut self.nodes[id as usize];
            node.size = size;
            node.entries = entries;
            node.subtree_modified = subtree_modified;
            node.accessed = accessed;
            node.traits = node.traits.without(Traits::HOLDS_SHARED);
            if holds_shared {
                node.traits.insert(Traits::HOLDS_SHARED);
            }
        }
    }

    /// How many slots of the arena hold nodes taken out of the tree.
    #[must_use]
    pub const fn detached(&self) -> usize {
        self.detached
    }

    /// Lays the arena out again in the order a fresh scan would have: level
    /// by level, each level in the listing order, with no slots for nodes
    /// taken out.
    ///
    /// Ids change — every one of them may — so a window holding ids finds its
    /// place again by path. A tree kept up to date is compacted when it is
    /// saved, which is also what makes a saved tree and a fresh scan of the
    /// same disk the same arena, node for node.
    pub fn compact(&mut self) {
        let mut order: Vec<NodeId> = Vec::with_capacity(self.len());
        order.push(ROOT);
        let mut next = 0;
        while next < order.len() {
            let id = order[next];
            order.extend_from_slice(&self.nodes[id as usize].children);
            next += 1;
        }

        let mut renumbered = vec![DETACHED; self.nodes.len()];
        for (new, &old) in order.iter().enumerate() {
            renumbered[old as usize] = NodeId::try_from(new).expect("fewer live nodes than slots");
        }

        let mut old = std::mem::take(&mut self.nodes);
        self.nodes = order
            .iter()
            .map(|&id| {
                let mut node = std::mem::replace(&mut old[id as usize], Node::new(String::new(), DETACHED, Kind::File));
                node.parent = renumbered[node.parent as usize];
                for child in &mut node.children {
                    *child = renumbered[*child as usize];
                }
                node
            })
            .collect();
        self.detached = 0;
    }

    /// Rebuilds the absolute path of a node by walking up to the root.
    #[must_use]
    pub fn path_of(&self, id: NodeId) -> PathBuf {
        let mut parts = Vec::new();
        let mut at = id;
        while at != ROOT {
            let node = self.node(at);
            parts.push(node.name.as_str());
            at = node.parent;
        }

        let mut path = self.root.clone();
        for part in parts.iter().rev() {
            path.push(part);
        }
        path
    }

    /// Changes one node in place.
    ///
    /// The one writable door onto a node after it has been pushed, and it exists
    /// for exactly one caller: [`crate::links::count_shared_once`], which has to
    /// move bytes off a second name. Handing out `&mut Node` freely would let a
    /// consumer rewrite a size the roll-up has already folded upward, which is a
    /// tree whose leaves and totals disagree.
    ///
    /// # Panics
    ///
    /// If `id` is not in this tree.
    pub fn mark(&mut self, id: NodeId, change: impl FnOnce(&mut Node)) {
        change(&mut self.nodes[id as usize]);
    }

    /// Appends a child under `parent` and returns its id.
    ///
    /// # Panics
    ///
    /// If the tree already holds `u32::MAX` nodes.
    pub fn push(&mut self, parent: NodeId, node: Node) -> NodeId {
        let id = NodeId::try_from(self.nodes.len()).expect("a tree of more than u32::MAX entries");
        self.nodes.push(node);
        self.nodes[parent as usize].children.push(id);
        id
    }

    /// Rolls every file's size, subtree mtime, access time and entry count up
    /// into its ancestors.
    ///
    /// One reverse pass: because a parent is always pushed before its children,
    /// walking backwards visits every child before its parent, so each node is
    /// complete by the time it is folded into the one above.
    pub fn roll_up(&mut self) {
        for index in (1..self.nodes.len()).rev() {
            if self.nodes[index].parent == DETACHED {
                continue;
            }
            let (size, subtree_modified, accessed, entries, traits, parent) = {
                let node = &self.nodes[index];
                (node.size, node.subtree_modified, node.accessed, node.entries, node.traits, node.parent as usize)
            };
            let parent = &mut self.nodes[parent];

            parent.size.add(size);
            parent.entries = parent.entries.saturating_add(entries);
            // A folder inherits the fact that something under it is a second
            // name, so a directory reading `0 B` can say why. Only this one
            // trait travels upward: "compressed" or "sparse" are true of a file
            // and meaningless of the folder above it, whereas "there are shared
            // bytes in here" is exactly a statement about the folder.
            if traits.has(Traits::LINKED) || traits.has(Traits::HOLDS_SHARED) {
                parent.traits.insert(Traits::HOLDS_SHARED);
            }
            parent.subtree_modified = newer(parent.subtree_modified, subtree_modified);
            // A folder starts with no access time of its own - scanners give
            // it none - so this is the newest of the files beneath it.
            parent.accessed = newer(parent.accessed, accessed);
        }
    }

    /// The children of `id`, largest first on `basis`.
    ///
    /// A convenience over [`crate::order::children`] for the one order the
    /// product treats as its default. Anything else — a column the reader
    /// picked, a direction they flipped — goes through `order`, which is where
    /// the rules about absence and ties live.
    #[must_use]
    pub fn children_by_size(&self, id: NodeId, basis: SizeBasis) -> Vec<NodeId> {
        let key = match basis {
            SizeBasis::Allocated => crate::order::SortKey::Allocated,
            SizeBasis::Logical => crate::order::SortKey::Logical,
        };
        crate::order::children(
            self,
            id,
            crate::order::Sort {
                key,
                direction: crate::order::Direction::Descending,
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn at(secs: u64) -> Option<SystemTime> {
        Some(SystemTime::UNIX_EPOCH + Duration::from_secs(secs))
    }

    fn file(name: &str, parent: NodeId, size: Size, modified: Option<SystemTime>) -> Node {
        Node {
            size,
            modified,
            subtree_modified: modified,
            ..Node::new(name.into(), parent, Kind::File)
        }
    }

    fn directory(name: &str, parent: NodeId, modified: Option<SystemTime>) -> Node {
        Node {
            modified,
            subtree_modified: modified,
            ..Node::new(name.into(), parent, Kind::Directory)
        }
    }

    /// Builds: root / { a / { one.bin, two.bin }, b / old.bin }
    fn sample() -> Tree {
        let mut tree = Tree::new(PathBuf::from("C:/scan"), Some(4096));

        let a = tree.push(ROOT, directory("a", ROOT, at(500)));
        tree.push(a, file("one.bin", a, Size { logical: 10, allocated: 4096 }, at(900)));
        tree.push(a, file("two.bin", a, Size { logical: 20, allocated: 4096 }, at(100)));

        // A tool touched `b` today; nothing inside it has changed in years.
        let b = tree.push(ROOT, directory("b", ROOT, at(9_000)));
        tree.push(
            b,
            file(
                "old.bin",
                b,
                Size {
                    logical: 8192,
                    allocated: 8192,
                },
                at(50),
            ),
        );

        tree.roll_up();
        tree
    }

    #[test]
    fn a_folder_costs_what_its_contents_cost_on_disk() {
        let tree = sample();
        let a = tree.node(tree.root().children[0]);

        // Two tiny files: thirty logical bytes, two whole clusters on disk.
        // Reporting 30 here is the lie the product exists to stop telling.
        assert_eq!(a.size, Size { logical: 30, allocated: 8192 });
    }

    #[test]
    fn the_root_sums_the_whole_tree() {
        let tree = sample();
        assert_eq!(
            tree.root().size,
            Size {
                logical: 8222,
                allocated: 16_384
            }
        );
        assert_eq!(tree.root().entries, 6);
    }

    #[test]
    fn the_age_of_a_layer_is_the_newest_thing_in_it() {
        let tree = sample();
        let a = tree.node(tree.root().children[0]);
        assert_eq!(a.subtree_modified, at(900), "a folder is as fresh as its freshest file");
    }

    #[test]
    fn a_folders_own_mtime_is_kept_beside_its_subtree_one() {
        // `b` itself was written at 9000; the only thing in it was written at
        // 50. Both numbers survive the roll-up, which is what lets a later rule
        // say "touched recently, but nothing inside has moved in years".
        let tree = sample();
        let b = tree.node(tree.root().children[1]);
        assert_eq!(b.modified, at(9_000));

        let old = tree.node(b.children[0]);
        assert_eq!(old.modified, at(50));
        assert_eq!(old.subtree_modified, at(50));
    }

    #[test]
    fn a_missing_timestamp_does_not_erase_a_present_one() {
        let mut tree = Tree::new(PathBuf::from("C:/scan"), None);
        tree.push(ROOT, file("dated.bin", ROOT, Size::flat(1), at(700)));
        tree.push(ROOT, file("undated.bin", ROOT, Size::flat(1), None));
        tree.roll_up();

        assert_eq!(tree.root().subtree_modified, at(700));
    }

    #[test]
    fn a_path_is_rebuilt_from_the_names_on_the_way_up() {
        let tree = sample();
        let a = tree.root().children[0];
        let one = tree.node(a).children[0];
        assert_eq!(tree.path_of(one), PathBuf::from("C:/scan/a/one.bin"));
        assert_eq!(tree.path_of(ROOT), PathBuf::from("C:/scan"));
    }

    #[test]
    fn children_sort_by_what_the_volume_gives_up_by_default() {
        let tree = sample();
        // `b` holds one 8192-byte file; `a` holds two files worth 8192 on disk
        // but only 30 bytes logically. On disk they tie, so the name breaks it;
        // read logically, `b` wins by a mile. The two orders differing is the
        // whole reason both numbers are kept.
        let on_disk = tree.children_by_size(ROOT, SizeBasis::Allocated);
        assert_eq!(tree.node(on_disk[0]).name, "a", "a tie breaks on name, not on scan order");

        let logical = tree.children_by_size(ROOT, SizeBasis::Logical);
        assert_eq!(tree.node(logical[0]).name, "b");
    }

    #[test]
    fn a_volume_root_is_named_after_itself() {
        // A drive root has no file name. An empty first row would be a bug on
        // the first screen anyone sees.
        let tree = Tree::new(PathBuf::from("C:/"), Some(4096));
        assert!(!tree.root().name.is_empty());
    }

    #[test]
    fn what_could_not_be_read_is_kept_rather_than_hidden() {
        let mut tree = Tree::new(PathBuf::from("C:/scan"), None);
        tree.skip(PathBuf::from("C:/scan/locked"), "access is denied".into());
        assert_eq!(tree.skipped().len(), 1);
    }

    #[test]
    fn names_are_listed_ignoring_case_and_then_exactly() {
        let mut names = vec!["beta", "Alpha", "alpha", "ALPHA", "a", "Zed", "b.txt", "B"];
        names.sort_by(|a, b| listing_order(a, b));
        assert_eq!(names, ["a", "ALPHA", "Alpha", "alpha", "B", "b.txt", "beta", "Zed"]);
    }

    #[test]
    fn the_listing_order_is_total_on_names_that_differ_only_in_case() {
        // A case-sensitive directory can hold both, and an order that called
        // them equal would leave the node order to whichever the sort met first.
        assert_ne!(listing_order("Readme", "README"), Ordering::Equal);
        assert_eq!(listing_order("Readme", "README"), listing_order("README", "Readme").reverse());
    }

    #[test]
    fn a_tree_says_which_scanner_read_it_and_why_it_was_not_the_faster_one() {
        let mut tree = Tree::new(PathBuf::from("C:/scan"), None);
        assert_eq!(tree.scanned_by(), "");
        assert_eq!(tree.fallback(), None);

        tree.record_scanner("walk");
        tree.record_fallback("the volume is busy".into());
        assert_eq!(tree.scanned_by(), "walk");
        assert_eq!(tree.fallback(), Some("the volume is busy"));
    }
}
