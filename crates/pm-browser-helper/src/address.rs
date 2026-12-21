//! Reading web addresses: their origin and host, and what counts as a web address at all.

/// Whether `url` is an `http` or `https` address, in any case of letters.
#[must_use]
pub fn is_web_address(url: &str) -> bool {
    let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

/// The authority of a web address without a login, such as `example.com:8443`; nothing for an address that is not a web address.
fn authority_of(url: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?;
    (!host.is_empty()).then_some((scheme, host))
}

/// The origin of the address `url`, such as `https://example.com:8443`; nothing for an address without one.
#[must_use]
pub fn origin_of(url: &str) -> Option<String> {
    authority_of(url).map(|(scheme, host)| format!("{scheme}://{host}"))
}

/// The host of the address `url` with its port, such as `example.com:8443`; nothing for an address that is not a web address.
#[must_use]
pub fn host_of(url: &str) -> Option<String> {
    authority_of(url).map(|(_, host)| host.to_string())
}

/// The day `seconds` after 1970 falls on, written `2026-12-21`.
#[must_use]
pub fn date_of(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400) + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The origin is the scheme and the authority without a login, and only web addresses have one.
    #[test]
    fn origins_come_from_web_addresses() {
        assert_eq!(
            origin_of("https://user@example.com:8443/a?b#c").as_deref(),
            Some("https://example.com:8443")
        );
        assert_eq!(
            origin_of("http://localhost/").as_deref(),
            Some("http://localhost")
        );
        assert_eq!(origin_of("about:blank"), None);
        assert_eq!(origin_of("file:///tmp/a"), None);
    }

    /// The host keeps its port and only web addresses have one.
    #[test]
    fn hosts_come_from_web_addresses() {
        assert_eq!(
            host_of("http://127.0.0.1:8080/x").as_deref(),
            Some("127.0.0.1:8080")
        );
        assert_eq!(host_of("data:text/html,hi"), None);
    }

    /// Only http and https count, in any case.
    #[test]
    fn web_addresses_are_http_and_https() {
        assert!(is_web_address("HTTPS://example.com"));
        assert!(is_web_address("http://a"));
        assert!(!is_web_address("mailto:a@b.c"));
        assert!(!is_web_address("javascript:alert(1)"));
        assert!(!is_web_address(""));
    }

    /// Days since 1970 become calendar dates, leap days included.
    #[test]
    fn dates_are_calendar_days() {
        assert_eq!(date_of(0), "1970-01-01");
        assert_eq!(date_of(951_782_400), "2000-02-29");
        assert_eq!(date_of(1_798_000_000), "2026-12-23");
    }
}
