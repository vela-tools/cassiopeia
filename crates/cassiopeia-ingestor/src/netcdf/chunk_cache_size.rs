use netcdf_reader::NcOpenOptions;

/// The most decompressed bytes a chunk cache is sized to hold: 1 GiB.
const CACHED_BYTES_LIMIT: u64 = 1 << 30;

/// The chunks a walk over a `NetCDF-4` file keeps decompressed at once so that it decompresses each
/// chunk once, and their decompressed size.
///
/// The reader keeps one least-recently-used chunk cache per file, shared by every variable read through
/// it, and evicts a chunk once either its slot count or its byte limit is reached: 521 chunks and
/// 64 MiB by default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChunkCacheSize {
    /// The chunks.
    slots: u64,
    /// Their decompressed size in bytes.
    bytes: u64,
}

/// How a file is opened for a walk over its chunks.
pub enum CacheSizing {
    /// With the reader's default cache, which already holds the chunks.
    Default,
    /// With these options, whose cache is sized for the chunks.
    Sized(NcOpenOptions),
    /// With the reader's default cache, because the chunks are larger than 1 GiB: a chunk the cache
    /// evicted is decompressed again when the walk comes back to it.
    OverLimit,
}

impl ChunkCacheSize {
    /// `slots` chunks of `chunk_bytes` decompressed bytes each.
    #[must_use]
    pub const fn of_chunks(slots: u64, chunk_bytes: u64) -> ChunkCacheSize {
        ChunkCacheSize {
            slots,
            bytes: slots.saturating_mul(chunk_bytes),
        }
    }

    /// The chunks.
    #[must_use]
    pub const fn slots(self) -> u64 {
        self.slots
    }

    /// Their decompressed size in bytes.
    #[must_use]
    pub const fn bytes(self) -> u64 {
        self.bytes
    }

    /// The chunks of two variables read together.
    #[must_use]
    pub const fn plus(self, other: ChunkCacheSize) -> ChunkCacheSize {
        ChunkCacheSize {
            slots: self.slots.saturating_add(other.slots),
            bytes: self.bytes.saturating_add(other.bytes),
        }
    }

    /// The larger of two sets of chunks read one after the other, dimension by dimension.
    #[must_use]
    pub fn max(self, other: ChunkCacheSize) -> ChunkCacheSize {
        ChunkCacheSize {
            slots: self.slots.max(other.slots),
            bytes: self.bytes.max(other.bytes),
        }
    }

    /// How to open the file so its cache holds the chunks: the default cache when it already holds them,
    /// and otherwise one widened to them, unless they are larger than 1 GiB.
    #[must_use]
    pub fn widened(self) -> CacheSizing {
        let defaults = NcOpenOptions::default();
        let (Ok(slots), Ok(bytes)) = (usize::try_from(self.slots), usize::try_from(self.bytes)) else {
            return CacheSizing::OverLimit;
        };
        if slots <= defaults.chunk_cache_slots && bytes <= defaults.chunk_cache_bytes {
            return CacheSizing::Default;
        }
        if self.bytes > CACHED_BYTES_LIMIT {
            return CacheSizing::OverLimit;
        }
        CacheSizing::Sized(NcOpenOptions {
            chunk_cache_slots: slots.max(defaults.chunk_cache_slots),
            chunk_cache_bytes: bytes.max(defaults.chunk_cache_bytes),
            ..defaults
        })
    }

    /// How to open the file so its cache holds the chunks and nothing more, unless they are larger than
    /// 1 GiB.
    ///
    /// A cache of as many slots as there are chunks evicts each chunk once the walk is done with it,
    /// where the default cache would keep up to 64 MiB of chunks the walk never reads again. The slots
    /// bound the cache, and its byte limit is put out of reach: the reader takes a chunk's bytes off its
    /// count when its byte limit evicts the chunk, but not when its slot limit does, so a byte limit
    /// that the slots reach first goes on counting chunks long evicted, and once that count passes the
    /// limit the cache evicts every chunk as soon as the next one is read. No chunks need no cache: the
    /// reader then decompresses every chunk it reads without keeping it.
    #[must_use]
    pub fn exact(self) -> CacheSizing {
        let Ok(slots) = usize::try_from(self.slots) else {
            return CacheSizing::OverLimit;
        };
        if self.bytes > CACHED_BYTES_LIMIT {
            return CacheSizing::OverLimit;
        }
        let (chunk_cache_slots, chunk_cache_bytes) = match slots {
            // The reader replaces a cache of no slots with its default 521.
            0 => (1, 0),
            slots => (slots, usize::MAX),
        };
        CacheSizing::Sized(NcOpenOptions {
            chunk_cache_slots,
            chunk_cache_bytes,
            ..NcOpenOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::netcdf::chunk_cache_size::{CacheSizing, ChunkCacheSize};
    use pretty_assertions::assert_eq;

    #[test]
    fn chunks_of_one_size_take_their_count_times_that_size() {
        let size = ChunkCacheSize::of_chunks(625, 6_400);
        assert_eq!((size.slots(), size.bytes()), (625, 4_000_000));
    }

    #[test]
    fn variables_read_together_add_up_and_groups_read_in_turn_take_the_larger_of_each() {
        let small = ChunkCacheSize::of_chunks(10, 90);
        let large = ChunkCacheSize::of_chunks(700, 1);
        assert_eq!(small.plus(large), ChunkCacheSize { slots: 710, bytes: 1_600 });
        assert_eq!(small.max(large), ChunkCacheSize { slots: 700, bytes: 900 });
    }

    #[test]
    fn chunks_the_default_cache_holds_keep_it() {
        assert!(matches!(ChunkCacheSize::of_chunks(521, 1_000).widened(), CacheSizing::Default));
        assert!(matches!(ChunkCacheSize::default().widened(), CacheSizing::Default));
    }

    #[test]
    fn more_chunks_than_the_default_cache_holds_widen_it_and_keep_its_byte_limit() {
        let CacheSizing::Sized(options) = ChunkCacheSize::of_chunks(1_875, 6_400).widened() else {
            panic!("expected a widened cache");
        };
        assert_eq!((options.chunk_cache_slots, options.chunk_cache_bytes), (1_875, 64 << 20));
    }

    #[test]
    fn larger_chunks_than_the_default_cache_holds_widen_its_byte_limit_and_keep_its_slots() {
        let CacheSizing::Sized(options) = ChunkCacheSize::of_chunks(10, 10 << 20).widened() else {
            panic!("expected a widened cache");
        };
        assert_eq!((options.chunk_cache_slots, options.chunk_cache_bytes), (521, 100 << 20));
    }

    #[test]
    fn chunks_larger_than_one_gibibyte_keep_the_default_cache() {
        assert!(matches!(ChunkCacheSize::of_chunks(2, 1 << 30).widened(), CacheSizing::OverLimit));
        assert!(matches!(ChunkCacheSize::of_chunks(2, 1 << 30).exact(), CacheSizing::OverLimit));
    }

    #[test]
    fn an_exact_cache_has_a_slot_for_each_chunk_whether_more_or_fewer_than_the_default_and_no_byte_limit_in_reach() {
        let CacheSizing::Sized(fewer) = ChunkCacheSize::of_chunks(3, 9_000_000).exact() else {
            panic!("expected a sized cache");
        };
        assert_eq!((fewer.chunk_cache_slots, fewer.chunk_cache_bytes), (3, usize::MAX));
        let CacheSizing::Sized(more) = ChunkCacheSize::of_chunks(1_875, 6_400).exact() else {
            panic!("expected a sized cache");
        };
        assert_eq!((more.chunk_cache_slots, more.chunk_cache_bytes), (1_875, usize::MAX));
    }

    #[test]
    fn no_chunks_take_an_exact_cache_that_keeps_none() {
        let CacheSizing::Sized(options) = ChunkCacheSize::default().exact() else {
            panic!("expected a sized cache");
        };
        assert_eq!((options.chunk_cache_slots, options.chunk_cache_bytes), (1, 0));
    }
}
