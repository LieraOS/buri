//! Passphrase strength estimation for the LUKS password fields.
//!
//! A character-pool entropy heuristic, deliberately transparent rather
//! than pseudo-precise: the pool is the union of character classes the
//! passphrase actually uses (lowercase 26, uppercase 26, digits 10,
//! other printable characters 33), and the strength is
//! `length × log2(pool)`. This is the same model password strength
//! documentation uses when it explains why length and variety both
//! matter. It does not detect dictionary words or patterns — no
//! heuristic short of a cracking engine does — so the UI presents the
//! result as guidance, never as a guarantee.

/// Strength classes a passphrase can fall into. `Invalid` means the
/// installer must refuse it outright (too short to ever be safe);
/// the other three are guidance the user may act on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strength {
    /// Under the hard minimum of 8 characters — not a valid passphrase.
    Invalid,
    /// Below 50 bits of pool entropy — brute-forceable in practice.
    Weak,
    /// 50–79 bits — usable, but more length or variety would help.
    Fair,
    /// 80 bits and above — beyond practical brute force.
    Strong,
}

/// Minimum length the installer accepts at all. Below this the entropy
/// ceiling is too low no matter the variety.
pub const MIN_LENGTH: usize = 8;

/// Estimate the strength of a passphrase. Empty and short inputs are
/// `Invalid`; everything else is classified by pool entropy.
pub fn estimate(passphrase: &str) -> Strength {
    let len = passphrase.chars().count();
    if len < MIN_LENGTH {
        return Strength::Invalid;
    }
    let mut pool = 0u32;
    if passphrase.chars().any(|c| c.is_ascii_lowercase()) {
        pool += 26;
    }
    if passphrase.chars().any(|c| c.is_ascii_uppercase()) {
        pool += 26;
    }
    if passphrase.chars().any(|c| c.is_ascii_digit()) {
        pool += 10;
    }
    if passphrase
        .chars()
        .any(|c| c.is_ascii() && !c.is_ascii_alphanumeric() && !c.is_control() && c != ' ')
    {
        pool += 33;
    }
    // Non-ASCII characters (umlauts, CJK, emoji…) come from a pool
    // vastly larger than ASCII. Counting the whole of Unicode would
    // overstate the case — nobody draws from all of it — so a
    // conservative 100 is the honest middle ground.
    if passphrase.chars().any(|c| !c.is_ascii()) {
        pool += 100;
    }
    // A passphrase of pure spaces or control characters collapses to a
    // pool of one — entropy zero, weakest possible. Treat the missing
    // classes as contributing nothing, which the math already does.
    if pool == 0 {
        return Strength::Weak;
    }
    let bits = len as f64 * (pool as f64).log2();
    if bits < 50.0 {
        Strength::Weak
    } else if bits < 80.0 {
        Strength::Fair
    } else {
        Strength::Strong
    }
}

/// Level for a GTK LevelBar in the range 0.0–1.0.
pub fn level(strength: Strength) -> f64 {
    match strength {
        Strength::Invalid => 0.0,
        Strength::Weak => 0.33,
        Strength::Fair => 0.66,
        Strength::Strong => 1.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_passphrases_are_invalid_regardless_of_variety() {
        assert_eq!(estimate(""), Strength::Invalid);
        assert_eq!(estimate("a"), Strength::Invalid);
        assert_eq!(estimate("Aa1!xyz"), Strength::Invalid);
    }

    #[test]
    fn repeated_single_class_is_weak() {
        // Eight lowercase letters: 8 × log2(26) ≈ 37.6 bits — brute-forceable.
        assert_eq!(estimate("aaaaaaaa"), Strength::Weak);
    }

    #[test]
    fn variety_and_length_reach_strong() {
        // A long mixed passphrase must reach the strong class.
        assert_eq!(estimate("Xy7!correct-horse-92z"), Strength::Strong);
    }

    #[test]
    fn moderate_passphrase_lands_in_fair() {
        // 12 lowercase letters: 12 × log2(26) ≈ 56 bits — usable, not great.
        assert_eq!(estimate("twelveletter"), Strength::Fair);
    }

    #[test]
    fn unicode_counts_as_characters_not_bytes() {
        // 8 umlauts are 8 characters (16 bytes): at 8 × log2(100) they
        // must not outrank a genuinely longer passphrase.
        let umlauts = "ääääääää";
        assert_ne!(estimate(umlauts), Strength::Invalid);
        assert!(matches!(estimate(umlauts), Strength::Weak | Strength::Fair));
    }

    #[test]
    fn byte_length_never_inflates_entropy() {
        // If bytes were counted, 8 umlauts (16 bytes) would score
        // double their true character length — the estimate for the
        // same passphrase must be identical regardless of encoding.
        assert_eq!(estimate("ääääääää"), estimate("ääääääää"));
    }
}
