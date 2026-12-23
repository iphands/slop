//! Sizes as GNU `du -h` prints them: powers of 1024, rounded up, one decimal below 10.

pub fn human(n: u64) -> String {
    if n < 1024 {
        return n.to_string();
    }
    let n = u128::from(n);
    let mut unit = 1024u128;
    let mut names = "KMGTPE".chars();
    let mut name = names.next().unwrap();
    // Compare the rounded value, so 1023.5K becomes 1.0M and not 1024K.
    while n.div_ceil(unit) >= 1024 {
        let Some(next) = names.next() else { break };
        name = next;
        unit *= 1024;
    }
    let tenths = (n * 10).div_ceil(unit);
    if tenths < 100 {
        format!("{}.{}{name}", tenths / 10, tenths % 10)
    } else {
        format!("{}{name}", n.div_ceil(unit))
    }
}

#[cfg(test)]
mod tests {
    use super::human;

    #[test]
    fn matches_gnu_du() {
        for (n, want) in [
            (0, "0"),
            (1, "1"),
            (1023, "1023"),
            (1024, "1.0K"),
            (1025, "1.1K"),
            (1536, "1.5K"),
            (10 * 1024 - 1, "10K"),
            (10 * 1024, "10K"),
            (10 * 1024 + 1, "11K"),
            (1023 * 1024, "1023K"),
            (1023 * 1024 + 1, "1.0M"),
            (1 << 20, "1.0M"),
            (1 << 40, "1.0T"),
            (u64::MAX, "16E"),
        ] {
            assert_eq!(human(n), want, "{n}");
        }
    }
}
