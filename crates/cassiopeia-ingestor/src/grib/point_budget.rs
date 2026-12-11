use crate::grib::error::GribIngestError;

/// The most grid points the fields of one GRIB file may declare together.
///
/// A field costs memory by the points it declares, not by the bytes that encode them: a field packed
/// as one constant value declares any number of points in a few hundred bytes. Every field is held
/// until the whole file is read, and each of its points becomes a record, so the limit applies to the
/// file's total. It holds four fields of a quarter-degree global grid, at 1,038,240 points each.
pub const MAX_GRID_POINTS: u64 = 1 << 22;

/// Counts the grid points the fields of one GRIB file declare, so that the field taking the total past
/// [`MAX_GRID_POINTS`] is refused before it is decoded.
#[derive(Debug, Default)]
pub struct GridPointBudget {
    declared: u64,
}

impl GridPointBudget {
    /// Adds the points a field declares to the file's total.
    ///
    /// # Errors
    ///
    /// Returns [`GribIngestError::TooManyGridPoints`] when the total passes [`MAX_GRID_POINTS`].
    pub const fn admit(&mut self, points: u64) -> Result<(), GribIngestError> {
        let declared = self.declared.saturating_add(points);
        if declared > MAX_GRID_POINTS {
            return Err(GribIngestError::TooManyGridPoints {
                declared,
                limit: MAX_GRID_POINTS,
            });
        }
        self.declared = declared;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::grib::{
        error::GribIngestError,
        point_budget::{GridPointBudget, MAX_GRID_POINTS},
    };

    #[test]
    fn fields_declaring_exactly_the_limit_together_are_admitted() {
        let mut budget = GridPointBudget::default();
        budget.admit(MAX_GRID_POINTS - 1).unwrap();
        budget.admit(1).unwrap();
    }

    #[test]
    fn the_field_that_takes_the_total_past_the_limit_is_refused() {
        let mut budget = GridPointBudget::default();
        budget.admit(MAX_GRID_POINTS).unwrap();
        let error = budget.admit(1).unwrap_err();
        assert!(matches!(
            error,
            GribIngestError::TooManyGridPoints { declared, limit: MAX_GRID_POINTS } if declared == MAX_GRID_POINTS + 1
        ));
    }

    #[test]
    fn a_count_past_the_integer_range_saturates_and_is_refused() {
        let mut budget = GridPointBudget::default();
        budget.admit(1).unwrap();
        let error = budget.admit(u64::MAX).unwrap_err();
        assert!(matches!(error, GribIngestError::TooManyGridPoints { declared: u64::MAX, .. }));
    }
}
