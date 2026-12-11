use crate::netcdf::error::NetCdfIngestError;
use hdf5_reader::Hdf5File;
use netcdf_reader::NcVariable;

/// How a `NetCDF-4` variable is stored in chunks: each chunk's extent along each of the variable's
/// dimensions, and the decompressed size of one value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariableChunks {
    /// The chunk's extent along each dimension, in dimension order.
    extents: Vec<u32>,
    /// The decompressed size of one value in bytes.
    element_size: usize,
}

impl VariableChunks {
    /// Chunks of `extents` values along the variable's dimensions, of `element_size` bytes each.
    #[must_use]
    pub const fn new(extents: Vec<u32>, element_size: usize) -> VariableChunks {
        VariableChunks { extents, element_size }
    }

    /// How `variable` of the `NetCDF-4` file `hdf5` opens is chunked, or `None` when it is not.
    ///
    /// # Errors
    ///
    /// Returns [`NetCdfIngestError::Read`] when the variable's storage layout cannot be read.
    pub fn of(hdf5: &Hdf5File, variable: &NcVariable) -> Result<Option<VariableChunks>, NetCdfIngestError> {
        let dataset = hdf5.dataset(variable.name()).map_err(netcdf_reader::Error::from)?;
        let Some(extents) = dataset.chunks() else {
            return Ok(None);
        };
        let element_size = dataset.raw_element_size().map_err(netcdf_reader::Error::from)?;
        Ok(Some(VariableChunks { extents, element_size }))
    }

    /// The chunk's extent along the dimension at `position`, at least one.
    #[must_use]
    pub fn extent(&self, position: usize) -> u64 {
        self.extents.get(position).map_or(1, |&extent| u64::from(extent).max(1))
    }

    /// The chunks it takes to cover a dimension of `size` values at `position`, a partial last chunk
    /// counted as a chunk.
    #[must_use]
    pub fn along(&self, position: usize, size: u64) -> u64 {
        size.div_ceil(self.extent(position))
    }

    /// One chunk's decompressed size in bytes.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.extents
            .iter()
            .map(|&extent| u64::from(extent))
            .fold(u64::try_from(self.element_size).unwrap_or(u64::MAX), u64::saturating_mul)
    }
}

#[cfg(test)]
mod tests {
    use crate::netcdf::{
        fixture::{coordinate, variable, write},
        variable_chunks::VariableChunks,
    };
    use hdf5_reader::Hdf5File;
    use netcdf_reader::NcFile;
    use netcdf_writer::{NcFileBuilder, NcWriteFormat};
    use pretty_assertions::assert_eq;
    use temp_dir::TempDir;

    #[test]
    fn a_chunk_counts_its_extents_and_bytes_and_the_chunks_covering_a_dimension() {
        let chunks = VariableChunks::new(vec![100, 4, 4], 4);
        assert_eq!((chunks.extent(0), chunks.extent(2), chunks.extent(3)), (100, 4, 1));
        assert_eq!((chunks.along(0, 1000), chunks.along(1, 10)), (10, 3));
        assert_eq!(chunks.bytes(), 6_400);
    }

    #[test]
    fn a_chunked_variable_reads_its_chunks_and_a_contiguous_one_has_none() {
        let mut builder = NcFileBuilder::new();
        let time = coordinate(&mut builder, "time", &[0.0, 1.0, 2.0, 3.0], &[("units", "hours since 2026-01-01")]);
        let chunked = variable(&mut builder, "chunked", &[time], &[1.0; 4], &[]);
        builder.set_variable_chunking(chunked, [2_u64]).unwrap();
        variable(&mut builder, "contiguous", &[time], &[1.0; 4], &[]);
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("chunks.nc");
        write(&builder, &path, NcWriteFormat::Nc4);

        let file = NcFile::open(&path).unwrap();
        let hdf5 = Hdf5File::open(&path).unwrap();
        let chunks = |name: &str| VariableChunks::of(&hdf5, file.variable(name).unwrap()).unwrap();
        assert_eq!(chunks("chunked"), Some(VariableChunks::new(vec![2], 8)));
        assert_eq!(chunks("contiguous"), None);
    }
}
