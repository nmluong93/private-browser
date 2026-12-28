//! Bookmark and folder metadata, sealed per row, and the in-memory tree
//! built from it (threat model T8, ADR 0018).
//!
//! A bookmark's `meta` holds when it was added (to the hour), its place
//! in the bookmark order and its folder; a folder's holds its parent and
//! its place. Both are encrypted and bound to their row's key, so the
//! file shows neither creation order nor the folder structure. The tree
//! lives in memory instead ([`Marks`]), read once per store and bounded
//! by `MAX_BOOKMARKS` and `MAX_FOLDERS`.

use std::collections::{BTreeSet, HashMap};

use pb_ports::PlatformPort;
use rusqlite::Connection;

use crate::Error;
use crate::crypto::Keys;
use crate::suggest::Key;

/// The top level, as a folder id in the file.
pub(crate) const ROOT: u64 = 0;

/// Most bookmark folders.
pub const MAX_FOLDERS: usize = 1_000;
/// Deepest nesting of folders (a folder at the top level has depth 1).
pub const MAX_FOLDER_DEPTH: usize = 8;

/// A bookmark's metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BookmarkMeta {
    /// Milliseconds since the Unix epoch, rounded down to the hour.
    pub(crate) created_ms: u64,
    /// Place in the bookmark order (higher is newer).
    pub(crate) seq: u64,
    /// Folder id, [`ROOT`] for the top level.
    pub(crate) folder: u64,
}

/// A folder's metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FolderMeta {
    /// Parent folder id, [`ROOT`] for the top level.
    pub(crate) parent: u64,
    /// Place in the creation order.
    pub(crate) seq: u64,
}

fn words<const N: usize>(bytes: &[u8]) -> Option<[u64; N]> {
    if bytes.len() != N * 8 {
        return None;
    }
    let mut out = [0u64; N];
    for (word, chunk) in out.iter_mut().zip(bytes.chunks_exact(8)) {
        *word = u64::from_le_bytes(chunk.try_into().ok()?);
    }
    Some(out)
}

fn bytes<const N: usize>(words: [u64; N]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

impl BookmarkMeta {
    fn encode(self) -> Vec<u8> {
        bytes([self.created_ms, self.seq, self.folder])
    }

    fn decode(b: &[u8]) -> Option<Self> {
        let [created_ms, seq, folder] = words::<3>(b)?;
        Some(Self {
            created_ms,
            seq,
            folder,
        })
    }
}

impl FolderMeta {
    fn encode(self) -> Vec<u8> {
        bytes([self.parent, self.seq])
    }

    fn decode(b: &[u8]) -> Option<Self> {
        let [parent, seq] = words::<2>(b)?;
        Some(Self { parent, seq })
    }
}

/// Associated data: a column tag and the row's key, so a value cannot be
/// moved to another row or column.
pub(crate) fn context(tag: &[u8; 2], key: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(2 + key.len());
    out.extend_from_slice(tag);
    out.extend_from_slice(key);
    out
}

/// A folder id as stored: 8 bytes, big-endian.
pub(crate) fn folder_key(id: u64) -> [u8; 8] {
    id.to_be_bytes()
}

pub(crate) fn seal_bookmark(
    keys: &Keys,
    platform: &dyn PlatformPort,
    key: &[u8],
    meta: BookmarkMeta,
) -> Result<Vec<u8>, Error> {
    keys.seal(platform, &meta.encode(), &context(b"bm", key))
}

pub(crate) fn open_bookmark(keys: &Keys, key: &[u8], blob: &[u8]) -> Option<BookmarkMeta> {
    BookmarkMeta::decode(&keys.open(blob, &context(b"bm", key)).ok()?)
}

pub(crate) fn seal_folder(
    keys: &Keys,
    platform: &dyn PlatformPort,
    id: u64,
    meta: FolderMeta,
) -> Result<Vec<u8>, Error> {
    keys.seal(platform, &meta.encode(), &context(b"fm", &folder_key(id)))
}

fn open_folder(keys: &Keys, id: u64, blob: &[u8]) -> Option<FolderMeta> {
    FolderMeta::decode(&keys.open(blob, &context(b"fm", &folder_key(id))).ok()?)
}

/// Every bookmark's and folder's metadata, in memory, with each folder's
/// bookmarks in order. About 150 bytes per bookmark, so under 2 MB at
/// `MAX_BOOKMARKS`.
#[derive(Default)]
pub(crate) struct Marks {
    bookmarks: HashMap<Key, BookmarkMeta>,
    /// Each folder's bookmarks by place; empty folders have no entry.
    by_folder: HashMap<u64, BTreeSet<(u64, Key)>>,
    folders: HashMap<u64, FolderMeta>,
    /// The latest place given out to a bookmark or folder.
    last_seq: u64,
}

impl Marks {
    /// Read the tree from the file: opens every row's `meta`, so it runs
    /// once per store, in the background. Damaged rows go to the top level
    /// at place 0; a folder whose parent is missing, or whose parents loop
    /// (only a tampered file can hold that), goes to the top level too.
    pub(crate) fn load(conn: &Connection, keys: &Keys) -> Result<Self, Error> {
        let mut marks = Self::default();
        let mut stmt = conn.prepare_cached("SELECT id, meta FROM bookmark_folders")?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, Vec<u8>>(1)?))
        })?;
        for row in rows {
            let (id, meta) = row?;
            let Ok(id) = <[u8; 8]>::try_from(id.as_slice()).map(u64::from_be_bytes) else {
                continue;
            };
            if id == ROOT {
                continue;
            }
            let meta = open_folder(keys, id, &meta).unwrap_or(FolderMeta {
                parent: ROOT,
                seq: 0,
            });
            marks.last_seq = marks.last_seq.max(meta.seq);
            marks.folders.insert(id, meta);
        }
        let ids: Vec<u64> = marks.folders.keys().copied().collect();
        for id in ids {
            if marks.depth(id).is_none()
                && let Some(f) = marks.folders.get_mut(&id)
            {
                f.parent = ROOT;
            }
        }
        let mut stmt = conn.prepare_cached("SELECT url_key, meta FROM bookmarks")?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, Vec<u8>>(1)?))
        })?;
        for row in rows {
            let (key, meta) = row?;
            let Ok(key) = Key::try_from(key.as_slice()) else {
                continue;
            };
            let mut meta = open_bookmark(keys, &key, &meta).unwrap_or(BookmarkMeta {
                created_ms: 0,
                seq: 0,
                folder: ROOT,
            });
            if !marks.has_folder(meta.folder) {
                meta.folder = ROOT;
            }
            marks.insert(key, meta);
        }
        Ok(marks)
    }

    pub(crate) fn len(&self) -> usize {
        self.bookmarks.len()
    }

    pub(crate) fn folder_count(&self) -> usize {
        self.folders.len()
    }

    /// The next place to give out.
    pub(crate) fn next_seq(&mut self) -> u64 {
        self.last_seq = self.last_seq.saturating_add(1);
        self.last_seq
    }

    pub(crate) fn get(&self, key: &Key) -> Option<BookmarkMeta> {
        self.bookmarks.get(key).copied()
    }

    /// Add or replace a bookmark's metadata. O(log n).
    pub(crate) fn insert(&mut self, key: Key, meta: BookmarkMeta) {
        self.remove(&key);
        self.last_seq = self.last_seq.max(meta.seq);
        self.by_folder
            .entry(meta.folder)
            .or_default()
            .insert((meta.seq, key));
        self.bookmarks.insert(key, meta);
    }

    /// Forget a bookmark. O(log n).
    pub(crate) fn remove(&mut self, key: &Key) -> Option<BookmarkMeta> {
        let old = self.bookmarks.remove(key)?;
        if let Some(set) = self.by_folder.get_mut(&old.folder) {
            set.remove(&(old.seq, *key));
            if set.is_empty() {
                self.by_folder.remove(&old.folder);
            }
        }
        Some(old)
    }

    /// A folder's bookmarks, newest first, `limit` after `offset`.
    pub(crate) fn newest_in(
        &self,
        folder: u64,
        offset: usize,
        limit: usize,
    ) -> impl Iterator<Item = (&Key, u64)> {
        self.by_folder
            .get(&folder)
            .into_iter()
            .flat_map(|set| set.iter().rev())
            .skip(offset)
            .take(limit)
            .map(|(seq, key)| (key, *seq))
    }

    /// Every bookmark, newest first.
    pub(crate) fn all_newest(&self) -> Vec<(Key, BookmarkMeta)> {
        let mut all: Vec<(Key, BookmarkMeta)> =
            self.bookmarks.iter().map(|(k, m)| (*k, *m)).collect();
        all.sort_unstable_by_key(|(key, m)| std::cmp::Reverse((m.seq, *key)));
        all
    }

    /// Whether `id` is the top level or an existing folder.
    pub(crate) fn has_folder(&self, id: u64) -> bool {
        id == ROOT || self.folders.contains_key(&id)
    }

    pub(crate) fn folder(&self, id: u64) -> Option<FolderMeta> {
        self.folders.get(&id).copied()
    }

    pub(crate) fn set_folder(&mut self, id: u64, meta: FolderMeta) {
        self.last_seq = self.last_seq.max(meta.seq);
        self.folders.insert(id, meta);
    }

    pub(crate) fn remove_folder(&mut self, id: u64) {
        self.folders.remove(&id);
    }

    /// Every folder, oldest first.
    pub(crate) fn folders_in_order(&self) -> Vec<(u64, FolderMeta)> {
        let mut all: Vec<(u64, FolderMeta)> = self.folders.iter().map(|(k, m)| (*k, *m)).collect();
        all.sort_unstable_by_key(|(id, m)| (m.seq, *id));
        all
    }

    /// The folders directly inside `id`.
    pub(crate) fn child_folders(&self, id: u64) -> Vec<u64> {
        self.folders
            .iter()
            .filter(|(_, m)| m.parent == id)
            .map(|(k, _)| *k)
            .collect()
    }

    /// The bookmarks directly inside `id`.
    pub(crate) fn child_bookmarks(&self, id: u64) -> Vec<Key> {
        self.by_folder
            .get(&id)
            .map(|set| set.iter().map(|(_, k)| *k).collect())
            .unwrap_or_default()
    }

    /// How deep `id` sits: 0 for the top level, 1 for a folder in it.
    /// `None` when its parents loop or lead to a missing folder.
    pub(crate) fn depth(&self, id: u64) -> Option<usize> {
        let mut at = id;
        for depth in 0..=self.folders.len() {
            if at == ROOT {
                return Some(depth);
            }
            at = self.folders.get(&at)?.parent;
        }
        None
    }

    /// Whether `id` is `ancestor` or inside it.
    pub(crate) fn is_within(&self, id: u64, ancestor: u64) -> bool {
        let mut at = id;
        for _ in 0..=self.folders.len() {
            if at == ancestor {
                return true;
            }
            match self.folders.get(&at) {
                Some(f) => at = f.parent,
                None => return false,
            }
        }
        false
    }

    /// How many levels `id` and the folders inside it take: 1 for a folder
    /// with no subfolders.
    pub(crate) fn height(&self, id: u64) -> usize {
        let mut children: HashMap<u64, Vec<u64>> = HashMap::new();
        for (child, m) in &self.folders {
            children.entry(m.parent).or_default().push(*child);
        }
        let mut best = 0;
        let mut stack = vec![(id, 1usize)];
        while let Some((at, h)) = stack.pop() {
            best = best.max(h);
            if h > MAX_FOLDER_DEPTH + 1 {
                continue;
            }
            for c in children.get(&at).into_iter().flatten() {
                stack.push((*c, h + 1));
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(seq: u64, folder: u64) -> BookmarkMeta {
        BookmarkMeta {
            created_ms: 0,
            seq,
            folder,
        }
    }

    #[test]
    fn metadata_round_trips_and_rejects_other_lengths() {
        let b = BookmarkMeta {
            created_ms: 7_200_000,
            seq: 9,
            folder: u64::MAX,
        };
        assert_eq!(BookmarkMeta::decode(&b.encode()), Some(b));
        assert_eq!(BookmarkMeta::decode(&[0; 23]), None);
        let f = FolderMeta { parent: 3, seq: 4 };
        assert_eq!(FolderMeta::decode(&f.encode()), Some(f));
        assert_eq!(FolderMeta::decode(&[0; 24]), None);
    }

    #[test]
    fn folders_list_their_bookmarks_newest_first() {
        let mut m = Marks::default();
        m.set_folder(
            5,
            FolderMeta {
                parent: ROOT,
                seq: 1,
            },
        );
        m.insert([1; 16], meta(2, ROOT));
        m.insert([2; 16], meta(3, 5));
        m.insert([3; 16], meta(4, ROOT));
        assert_eq!(m.next_seq(), 5);
        let top: Vec<&Key> = m.newest_in(ROOT, 0, 10).map(|(k, _)| k).collect();
        assert_eq!(top, [&[3; 16], &[1; 16]]);
        // Moving re-files it.
        m.insert([1; 16], meta(2, 5));
        assert_eq!(m.child_bookmarks(5), [[1; 16], [2; 16]]);
        assert_eq!(m.newest_in(ROOT, 0, 10).count(), 1);
        assert_eq!(m.remove(&[3; 16]).map(|b| b.seq), Some(4));
        assert_eq!(m.newest_in(ROOT, 0, 10).count(), 0);
        assert!(!m.by_folder.contains_key(&ROOT), "empty sets are dropped");
        let all: Vec<u64> = m.all_newest().iter().map(|(_, b)| b.seq).collect();
        assert_eq!(all, [3, 2]);
    }

    /// A store whose file holds a validly sealed folder loop and a bookmark
    /// in a folder that does not exist: only a tampered file (or a bug)
    /// could, so loading must still give a usable tree.
    #[test]
    fn loading_breaks_folder_loops_and_files_orphans_at_the_top() {
        use std::sync::Arc;

        use pb_ports::fakes::{FakePlatform, InMemorySecureStore};

        use crate::DataStore;

        let p = Arc::new(FakePlatform::new(0));
        let mut s = DataStore::open_in_memory(&InMemorySecureStore::default(), p.clone()).unwrap();
        let a = s.create_folder("A", None).unwrap().0;
        let b = s.create_folder("B", Some(crate::FolderId(a))).unwrap().0;
        s.add_bookmark("https://orphan.test/", None).unwrap();
        // A's parent becomes B: a loop.
        let looped = seal_folder(&s.keys, p.as_ref(), a, FolderMeta { parent: b, seq: 1 }).unwrap();
        s.conn
            .execute(
                "UPDATE bookmark_folders SET meta = ?1 WHERE id = ?2",
                rusqlite::params![looped, &folder_key(a)[..]],
            )
            .unwrap();
        let key = s.keys.index("https://orphan.test/").unwrap();
        let lost = BookmarkMeta {
            created_ms: 0,
            seq: 7,
            folder: 999,
        };
        let orphan = seal_bookmark(&s.keys, p.as_ref(), &key, lost).unwrap();
        s.conn
            .execute(
                "UPDATE bookmarks SET meta = ?1 WHERE url_key = ?2",
                rusqlite::params![orphan, &key[..]],
            )
            .unwrap();
        let m = Marks::load(&s.conn, &s.keys).unwrap();
        assert!(
            m.depth(a).is_some() && m.depth(b).is_some(),
            "the loop is broken"
        );
        assert_eq!(m.get(&key).map(|b| (b.folder, b.seq)), Some((ROOT, 7)));
        assert_eq!(m.newest_in(ROOT, 0, 10).count(), 1);
    }

    #[test]
    fn depth_height_and_nesting_follow_parents() {
        let mut m = Marks::default();
        m.set_folder(
            1,
            FolderMeta {
                parent: ROOT,
                seq: 1,
            },
        );
        m.set_folder(2, FolderMeta { parent: 1, seq: 2 });
        m.set_folder(3, FolderMeta { parent: 2, seq: 3 });
        assert_eq!(m.depth(ROOT), Some(0));
        assert_eq!(m.depth(3), Some(3));
        assert_eq!(m.height(1), 3);
        assert_eq!(m.height(3), 1);
        assert!(m.is_within(3, 1));
        assert!(!m.is_within(1, 3));
        assert_eq!(m.child_folders(1), [2]);
        // A loop (only a tampered file) has no depth.
        m.set_folder(1, FolderMeta { parent: 3, seq: 1 });
        assert_eq!(m.depth(2), None);
        assert!(!m.is_within(2, 99));
    }
}
