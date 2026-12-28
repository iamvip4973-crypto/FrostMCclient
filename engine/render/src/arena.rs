//! Hands out ranges of a large buffer.

use std::collections::BTreeMap;

#[derive(Debug)]
pub struct Arena {
    /// Start and length of every free range. Neighbours are always joined.
    free: BTreeMap<u32, u32>,
}

impl Arena {
    pub fn new(range: std::ops::Range<u32>) -> Self {
        Self { free: BTreeMap::from([(range.start, range.end - range.start)]) }
    }

    pub fn alloc(&mut self, len: u32) -> Option<u32> {
        let (&start, &free) = self.free.iter().find(|&(_, &free)| free >= len)?;
        self.free.remove(&start);
        if free > len {
            self.free.insert(start + len, free - len);
        }
        Some(start)
    }

    pub fn free(&mut self, mut start: u32, mut len: u32) {
        if let Some((&before, &free)) = self.free.range(..start).next_back()
            && before + free == start
        {
            self.free.remove(&before);
            (start, len) = (before, free + len);
        }
        if let Some(after) = self.free.remove(&(start + len)) {
            len += after;
        }
        self.free.insert(start, len);
    }

    /// Whether nothing is handed out of this many from the start.
    pub fn is_whole(&self, len: u32) -> bool {
        self.free.get(&0) == Some(&len)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freed_ranges_join_again() {
        let mut arena = Arena::new(10..110);
        let ranges: Vec<_> = (0..10).map(|_| arena.alloc(10).unwrap()).collect();
        assert_eq!(arena.alloc(1), None);
        assert!(!arena.is_whole(100));
        for i in [3, 5, 4, 0, 9, 1, 2, 8, 6, 7] {
            arena.free(ranges[i], 10);
        }
        assert_eq!(arena.alloc(100), Some(10));
        let mut arena = Arena::new(0..8);
        assert!(arena.is_whole(8));
        arena.alloc(1);
        assert!(!arena.is_whole(8));
    }
}
