//! Heap usage of detecting a KMZ archive, measured by a counting global allocator.
//!
//! A KMZ entry can inflate to far more than its archive holds, so detection inflates only the head of
//! each `.kml` entry. The allocator counts every allocation in the process, so this file holds a
//! single test.

use cassiopeia_common::format::DataFormat;
use cassiopeia_data_profiler::profile_bytes;
use cassiopeia_encoding_detection::encoding_hint::EncodingHint;
use peak_alloc::PeakAlloc;
use std::io::{Cursor, Write};
use zip::{ZipWriter, write::SimpleFileOptions};

#[global_allocator]
static ALLOCATOR: PeakAlloc = PeakAlloc;

/// The mebibytes of spaces the archive's KML entry inflates to. Deflate shrinks them about a
/// thousandfold, so the archive holds a few dozen kilobytes.
const PADDING_MIB: usize = 32;

/// The most heap detection may add at once: well under the inflated entry, so inflating all of it
/// fails.
const HEAP_CEILING: usize = 4 << 20;

#[test]
fn detecting_a_kmz_never_inflates_a_whole_kml_entry() {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    writer.start_file("doc.kml", SimpleFileOptions::default()).unwrap();
    writer.write_all(br#"<kml xmlns="http://www.opengis.net/kml/2.2"><Document>"#).unwrap();
    let padding = vec![b' '; 1 << 20];
    (0..PADDING_MIB).for_each(|_| writer.write_all(&padding).unwrap());
    writer.write_all(b"</Document></kml>").unwrap();
    let archive = writer.finish().unwrap().into_inner();
    drop(padding);

    let baseline = ALLOCATOR.current_usage();
    ALLOCATOR.reset_peak_usage();
    let profile = profile_bytes(&archive, &EncodingHint::NONE).unwrap();
    let growth = ALLOCATOR.peak_usage().saturating_sub(baseline);

    assert_eq!(*profile.format(), DataFormat::Kmz);
    assert!(growth < HEAP_CEILING, "detecting the KMZ added {growth} heap bytes at its peak");
}
