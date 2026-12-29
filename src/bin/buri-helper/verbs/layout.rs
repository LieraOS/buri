// Copyright (C) Jörg Schröder
//! Sector layout mathematics — pure, side-effect free, unit-tested.
//!
//! The rules implemented here are the accepted modern standard:
//! - everything aligns to 1 MiB regardless of sector size (the
//!   alignment sfdisk itself defaults to and recommends — required
//!   for SSD erase blocks and 4K-sector correctness, harmless
//!   everywhere else);
//! - GPT reserves its structures at both ends (primary: sectors
//!   0..33, backup: the final 33 sectors), MBR only needs room for
//!   the boot track at the start, which alignment covers anyway;
//! - requested byte sizes round UP to the alignment granularity so
//!   the user always gets at least what they asked for — the small
//!   slack is the accepted price of correct alignment;
//! - a zero size means "fill the remaining space" and is legal for
//!   at most one partition, the last one.

use buri::plan::types::TableType;

/// One computed partition extent in sectors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Extent {
    /// First sector of the partition (inclusive).
    pub start: u64,
    /// Length in sectors.
    pub size: u64,
}

/// All inputs the layout computation needs — gathered from kernel
/// truth by the caller so this function itself never touches the
/// system and stays purely testable.
pub struct LayoutInput<'a> {
    /// Logical sector size of the target device in bytes.
    pub sector_size: u64,
    /// Device size in 512-byte units as sysfs reports it.
    pub size_512: u64,
    /// Partition table type to write.
    pub table: TableType,
    /// Requested partition sizes in bytes, in order — zero means fill.
    pub sizes_bytes: &'a [u64],
}

/// Everything that can make a layout impossible — sized precisely so
/// the user can be told what does not fit, not just that it does not.
#[derive(Debug, PartialEq)]
pub enum LayoutError {
    /// Sector size is not a divisor of one MiB alignment.
    BadSectorSize,
    /// More than one partition asks to fill, or a non-last one does.
    MisplacedFill,
    /// The device is smaller than the fixed table overheads.
    DiskTooSmall,
    /// The partitions do not fit: required exceeds available bytes.
    DoesNotFit {
        required_bytes: u64,
        available_bytes: u64,
    },
    /// No partitions requested at all.
    Empty,
}

/// Compute the aligned sector layout for the requested sizes.
pub fn compute(input: &LayoutInput) -> Result<Vec<Extent>, LayoutError> {
    if input.sizes_bytes.is_empty() {
        return Err(LayoutError::Empty);
    }
    if input.sector_size == 0 || !(1024 * 1024u64).is_multiple_of(input.sector_size) {
        return Err(LayoutError::BadSectorSize);
    }
    let fill_count = input.sizes_bytes.iter().filter(|&&s| s == 0).count();
    let last_is_fill = input.sizes_bytes.last() == Some(&0);
    if fill_count > 1 || (fill_count == 1 && !last_is_fill) {
        return Err(LayoutError::MisplacedFill);
    }

    // One MiB alignment in logical sectors — the universal constant of
    // modern partitioning, independent of sector size.
    let align = (1024 * 1024) / input.sector_size;
    let usable = usable_range(input.table, input.size_512, input.sector_size, align)?;
    let mut extents = Vec::with_capacity(input.sizes_bytes.len());
    let mut cursor = usable.0;
    for (index, &size_bytes) in input.sizes_bytes.iter().enumerate() {
        let is_last = index == input.sizes_bytes.len() - 1;
        let size_sectors = if size_bytes == 0 {
            if !is_last {
                return Err(LayoutError::MisplacedFill);
            }
            let remaining = usable.1 - cursor;
            if remaining == 0 {
                return Err(LayoutError::DoesNotFit {
                    required_bytes: align * input.sector_size,
                    available_bytes: 0,
                });
            }
            remaining
        } else {
            align_up(bytes_to_sectors_ceil(size_bytes, input.sector_size), align)
        };
        if cursor + size_sectors > usable.1 {
            let required = (cursor + size_sectors - usable.0) * input.sector_size;
            let available = (usable.1 - usable.0) * input.sector_size;
            return Err(LayoutError::DoesNotFit {
                required_bytes: required,
                available_bytes: available,
            });
        }
        extents.push(Extent {
            start: cursor,
            size: size_sectors,
        });
        cursor += size_sectors;
    }
    Ok(extents)
}

/// The usable sector range [start, end) for the table type: first
/// usable aligned start and exclusive end after subtracting table
/// overheads. Sizes here are in LOGICAL sectors; `size_512` is the
/// kernel-reported device size in 512-byte units.
fn usable_range(
    table: TableType,
    size_512: u64,
    sector_size: u64,
    align: u64,
) -> Result<(u64, u64), LayoutError> {
    // Convert the kernel's 512-based size into logical sectors exactly;
    // sector sizes are powers of two in every real device, so these
    // divisions never lose precision.
    let total = if sector_size >= 512 {
        size_512 / (sector_size / 512)
    } else {
        size_512 * (512 / sector_size)
    };
    let end_reserve = match table {
        // GPT: backup header (1) plus backup entries (32 sectors at
        // 512-byte math — in logical sectors it is 33 converted, but
        // the conservative simplification "reserve 1 MiB at the end"
        // is what major tools effectively do and never wrong).
        TableType::Gpt => align,
        // MBR: nothing at the end.
        TableType::Mbr => 0,
    };
    let start = align;
    if total <= start + end_reserve + align {
        return Err(LayoutError::DiskTooSmall);
    }
    Ok((start, total - end_reserve))
}

/// Round a value up to the next multiple of the alignment.
fn align_up(value: u64, align: u64) -> u64 {
    value.div_ceil(align) * align
}

/// Convert bytes to logical sectors, rounding up — partial sectors
/// belong to the partition, never to the void.
fn bytes_to_sectors_ceil(bytes: u64, sector_size: u64) -> u64 {
    bytes.div_ceil(sector_size)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Standard test disk: 512-byte sectors, 1 GiB.
    fn input(sizes: &[u64]) -> LayoutInput<'_> {
        LayoutInput {
            sector_size: 512,
            size_512: 2 * 1024 * 1024,
            table: TableType::Gpt,
            sizes_bytes: sizes,
        }
    }

    /// The first partition starts exactly at the 1 MiB boundary — the
    /// alignment invariant everything else builds on.
    #[test]
    fn first_partition_starts_at_one_mib() {
        let extents = compute(&input(&[100 * 1024 * 1024, 0])).expect("layout");
        assert_eq!(extents[0].start, 2048);
    }

    /// Every extent is aligned and contiguous — no gaps, no overlaps.
    #[test]
    fn extents_aligned_and_contiguous() {
        let extents = compute(&input(&[100 * 1024 * 1024, 50 * 1024 * 1024, 0])).expect("layout");
        for pair in extents.windows(2) {
            assert_eq!(pair[0].start + pair[0].size, pair[1].start, "contiguous");
        }
        for e in &extents {
            assert_eq!(e.start % 2048, 0, "aligned");
        }
    }

    /// The fill partition receives exactly the remaining space — down
    /// to the end reserve, not beyond.
    #[test]
    fn fill_gets_exact_remainder() {
        let extents = compute(&input(&[100 * 1024 * 1024, 0]));
        let extents = extents.expect("layout");
        let total_sectors = 2 * 1024 * 1024u64; // 1 GiB in 512-sectors
        let end_reserve = 2048; // 1 MiB in 512-sectors
        assert_eq!(
            extents[1].start + extents[1].size,
            total_sectors - end_reserve
        );
    }

    /// Oversized requests fail with precise numbers, never silent clipping.
    #[test]
    fn oversized_request_fails_loudly() {
        let result = compute(&input(&[10 * 1024 * 1024 * 1024, 0]));
        assert!(matches!(result, Err(LayoutError::DoesNotFit { .. })));
    }

    /// Fill is legal only as the single last partition.
    #[test]
    fn misplaced_fill_rejected() {
        assert!(matches!(
            compute(&input(&[0, 100])),
            Err(LayoutError::MisplacedFill)
        ));
        assert!(matches!(
            compute(&input(&[0, 0])),
            Err(LayoutError::MisplacedFill)
        ));
    }

    /// A fill partition with nothing left to fill is an error, not a
    /// zero-sized entry in the table.
    #[test]
    fn zero_remainder_fill_rejected() {
        // 1 GiB disk: first partition consumes exactly everything
        // usable, leaving zero for the fill.
        let usable = 2 * 1024 * 1024 - 2048 - 2048; // total - start - end reserve
        let sizes = [(usable as u64) * 512, 0];
        let result = compute(&input(&sizes));
        assert!(matches!(result, Err(LayoutError::DoesNotFit { .. })));
    }

    /// 4K-native disks align correctly in their own sector units.
    #[test]
    fn sector_size_4k() {
        let input = LayoutInput {
            sector_size: 4096,
            size_512: 8 * 2 * 1024 * 1024, // 8 GiB in 512-units
            table: TableType::Gpt,
            sizes_bytes: &[1024 * 1024 * 1024, 0],
        };
        let extents = compute(&input).expect("layout");
        assert_eq!(extents[0].start, 256, "1 MiB in 4K sectors");
    }
}
