#[cfg(feature = "std")]
extern crate std;

#[cfg_attr(not(feature = "std"), allow(unused_imports))]
use crate::ffi;

#[cfg(feature = "std")]
use std::string::String;

/// IDNA struct implements the `to_ascii` and `to_unicode` functions from the Unicode Technical
/// Standard supporting a wide range of systems. It is suitable for URL parsing.
/// For more information, [read the specification](https://www.unicode.org/reports/tr46/#ToUnicode)
pub struct Idna {}

impl Idna {
    /// Process international domains according to the UTS #46 standard.
    /// Returns empty string if the input is invalid.
    ///
    /// For more information, [read the specification](https://www.unicode.org/reports/tr46/#ToUnicode)
    ///
    /// ```
    /// use ada_url::Idna;
    /// assert_eq!(Idna::unicode("xn--meagefactory-m9a.ca"), "meßagefactory.ca");
    /// ```
    #[must_use]
    #[cfg(feature = "std")]
    pub fn unicode(input: &str) -> String {
        // ada only rewrites labels that are ASCII and start with "xn--", so it
        // returns any other ASCII input unchanged.
        if input.is_ascii() && !input.split('.').any(|label| label.starts_with("xn--")) {
            return input.into();
        }
        unsafe { ffi::ada_idna_to_unicode(input.as_ptr().cast(), input.len()) }
            .as_ref()
            .into()
    }

    /// Process international domains according to the UTS #46 standard.
    /// Returns empty string if the input is invalid.
    ///
    /// For more information, [read the specification](https://www.unicode.org/reports/tr46/#ToASCII)
    ///
    /// ```
    /// use ada_url::Idna;
    /// assert_eq!(Idna::ascii("meßagefactory.ca"), "xn--meagefactory-m9a.ca");
    /// ```
    #[must_use]
    #[cfg(feature = "std")]
    pub fn ascii(input: &str) -> String {
        // ada maps an ASCII input to its ASCII lowercase form without further
        // processing (WHATWG "domain to ASCII" with beStrict = false).
        if input.is_ascii() {
            return input.to_ascii_lowercase();
        }
        unsafe { ffi::ada_idna_to_ascii(input.as_ptr().cast(), input.len()) }
            .as_ref()
            .into()
    }
}

#[cfg(test)]
mod tests {
    #[cfg_attr(not(feature = "std"), allow(unused_imports))]
    use crate::idna::*;

    #[test]
    fn unicode_should_work() {
        #[cfg(feature = "std")]
        assert_eq!(Idna::unicode("xn--meagefactory-m9a.ca"), "meßagefactory.ca");
    }

    #[test]
    fn ascii_should_work() {
        #[cfg(feature = "std")]
        assert_eq!(Idna::ascii("meßagefactory.ca"), "xn--meagefactory-m9a.ca");
    }

    #[cfg(feature = "std")]
    fn domains() -> std::vec::Vec<String> {
        use std::{borrow::ToOwned, format, vec::Vec};
        let mut domains: Vec<String> = [
            "",
            ".",
            "..",
            "a..b",
            ".example.",
            "EXAMPLE.COM",
            "xn--",
            "xn--.com",
            "XN--ZCA",
            "Xn--zca.example",
            "a.xn--zca",
            "a.XN--zca",
            "axn--zca",
            "xn--zca.",
            "xn--a.xn--zca",
            "a\0b.COM",
            "a b%41.com",
            "1.2.3.4",
            "[::1]",
        ]
        .into_iter()
        .map(ToOwned::to_owned)
        .collect();
        domains.push("A".repeat(20_000));
        domains.push(format!("xn--zca.{}", "a".repeat(20_000)));
        // IdnaTestV2.json holds lone surrogates that serde_json rejects as a
        // document, so decode the string values one line at a time instead.
        for path in ["tests/wpt/IdnaTestV2.json", "tests/wpt/toascii.json"] {
            let json = std::fs::read_to_string(path).unwrap();
            for line in json.lines() {
                let Some((_, value)) = line
                    .split_once("\"input\": ")
                    .or_else(|| line.split_once("\"output\": "))
                else {
                    continue;
                };
                if let Ok(value) = serde_json::from_str::<String>(value.trim_end_matches(',')) {
                    domains.push(value.to_ascii_uppercase());
                    domains.push(value);
                }
            }
        }
        assert!(domains.len() > 5000);
        domains
    }

    #[test]
    #[cfg(feature = "std")]
    fn ascii_matches_ada() {
        for domain in domains() {
            let expected: String =
                unsafe { crate::ffi::ada_idna_to_ascii(domain.as_ptr().cast(), domain.len()) }
                    .as_ref()
                    .into();
            assert_eq!(Idna::ascii(&domain), expected, "input: {domain:?}");
        }
    }

    #[test]
    #[cfg(feature = "std")]
    fn unicode_matches_ada() {
        for domain in domains() {
            let expected: String =
                unsafe { crate::ffi::ada_idna_to_unicode(domain.as_ptr().cast(), domain.len()) }
                    .as_ref()
                    .into();
            assert_eq!(Idna::unicode(&domain), expected, "input: {domain:?}");
        }
    }
}
