//! Visit counts and visit order, sealed per row (threat model T8,
//! ADR 0016).
//!
//! A history row's `meta` column holds its visit count and its place in
//! the visit order, encrypted and bound to the row's `url_key`. No value
//! in the file says how often a page was opened or which page came after
//! which; only the hour of the last visit stays, for expiry. (Where SQLite
//! puts new rows, and its log, follow write order until
//! `DataStore::compact`.) The order
//! lives in memory instead ([`VisitOrder`]), read once from the file per
//! store, bounded by `MAX_HISTORY`.

use std::collections::{BTreeSet, HashMap};

use pb_ports::PlatformPort;
use rusqlite::Connection;

use crate::Error;
use crate::crypto::Keys;

/// A page's visit count and its place in the visit order (higher is more
/// recent).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Meta {
    pub(crate) visits: u32,
    pub(crate) seq: u64,
}

const META_LEN: usize = 12;

impl Meta {
    fn encode(self) -> [u8; META_LEN] {
        let mut out = [0u8; META_LEN];
        out[..4].copy_from_slice(&self.visits.to_le_bytes());
        out[4..].copy_from_slice(&self.seq.to_le_bytes());
        out
    }

    fn decode(bytes: &[u8]) -> Option<Self> {
        let bytes: &[u8; META_LEN] = bytes.try_into().ok()?;
        let (visits, seq) = bytes.split_at(4);
        Some(Self {
            visits: u32::from_le_bytes(visits.try_into().ok()?),
            seq: u64::from_le_bytes(seq.try_into().ok()?),
        })
    }
}

/// Associated data for a row's `meta`: the column tag and the row's key,
/// so a value cannot be moved to another row.
fn context(key: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(2 + key.len());
    out.extend_from_slice(b"hm");
    out.extend_from_slice(key);
    out
}

pub(crate) fn seal_meta(
    keys: &Keys,
    platform: &dyn PlatformPort,
    key: &[u8],
    meta: Meta,
) -> Result<Vec<u8>, Error> {
    keys.seal(platform, &meta.encode(), &context(key))
}

/// `None` when the value was tampered with, moved, or is damaged.
pub(crate) fn open_meta(keys: &Keys, key: &[u8], blob: &[u8]) -> Option<Meta> {
    Meta::decode(&keys.open(blob, &context(key)).ok()?)
}

/// The visit order of every history row, in memory. Rows whose `meta`
/// does not open get place 0, so they are evicted first; ties are in key
/// order, which says nothing about visits. Each page's 32-byte key is held
/// twice with map overhead, about 200 bytes, so at most about 2 MB at
/// `MAX_HISTORY` (the suggestions index holds more).
#[derive(Default)]
pub(crate) struct VisitOrder {
    by_seq: BTreeSet<(u64, Vec<u8>)>,
    by_key: HashMap<Vec<u8>, u64>,
}

impl VisitOrder {
    /// Read the order from the file: opens every row's `meta`, so it runs
    /// once per store, in the background (`warm_up` or the first write).
    pub(crate) fn load(conn: &Connection, keys: &Keys) -> Result<Self, Error> {
        let mut stmt = conn.prepare_cached("SELECT url_key, meta FROM history")?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, Vec<u8>>(1)?))
        })?;
        let mut order = Self::default();
        for row in rows {
            let (key, meta) = row?;
            let seq = open_meta(keys, &key, &meta).map_or(0, |m| m.seq);
            order.set(key, seq);
        }
        Ok(order)
    }

    /// The latest place given out, 0 when empty.
    pub(crate) fn last_seq(&self) -> u64 {
        self.by_seq.last().map_or(0, |(seq, _)| *seq)
    }

    pub(crate) fn len(&self) -> usize {
        self.by_key.len()
    }

    /// Record that `key` is now at place `seq`. O(log n).
    pub(crate) fn set(&mut self, key: Vec<u8>, seq: u64) {
        if let Some(old) = self.by_key.insert(key.clone(), seq) {
            self.by_seq.remove(&(old, key.clone()));
        }
        self.by_seq.insert((seq, key));
    }

    /// Forget `key`. O(log n).
    pub(crate) fn remove(&mut self, key: &[u8]) {
        if let Some((key, seq)) = self.by_key.remove_entry(key) {
            self.by_seq.remove(&(seq, key));
        }
    }

    /// Keys from the most recent, `limit` after `offset`. O(offset + limit).
    pub(crate) fn newest(&self, offset: usize, limit: usize) -> impl Iterator<Item = &[u8]> {
        self.by_seq
            .iter()
            .rev()
            .skip(offset)
            .take(limit)
            .map(|(_, key)| key.as_slice())
    }

    /// The oldest keys beyond the newest `keep`.
    pub(crate) fn beyond(&self, keep: usize) -> Vec<Vec<u8>> {
        let extra = self.len().saturating_sub(keep);
        self.by_seq
            .iter()
            .take(extra)
            .map(|(_, key)| key.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_order_lists_newest_first_and_evicts_oldest_first() {
        let mut o = VisitOrder::default();
        o.set(b"a".to_vec(), 1);
        o.set(b"b".to_vec(), 2);
        o.set(b"c".to_vec(), 3);
        o.set(b"a".to_vec(), 4);
        assert_eq!(o.len(), 3);
        assert_eq!(o.last_seq(), 4);
        let newest: Vec<&[u8]> = o.newest(0, 10).collect();
        assert_eq!(newest, [b"a".as_slice(), b"c", b"b"]);
        let page: Vec<&[u8]> = o.newest(1, 1).collect();
        assert_eq!(page, [b"c".as_slice()]);
        assert_eq!(o.beyond(2), [b"b".to_vec()]);
        assert!(o.beyond(3).is_empty());
        o.remove(b"c");
        o.remove(b"missing");
        assert_eq!(o.len(), 2);
        assert_eq!(o.by_seq.len(), 2);
        // Damaged rows share place 0 and are the first to go.
        o.set(b"y".to_vec(), 0);
        o.set(b"x".to_vec(), 0);
        assert_eq!(o.beyond(3), [b"x".to_vec()]);
    }

    #[test]
    fn meta_round_trips_and_rejects_other_lengths() {
        let m = Meta {
            visits: 7,
            seq: u64::MAX - 1,
        };
        assert_eq!(Meta::decode(&m.encode()), Some(m));
        assert_eq!(Meta::decode(&[0; 11]), None);
        assert_eq!(Meta::decode(&[0; 13]), None);
    }
}
