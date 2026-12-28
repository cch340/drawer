//! `shared/panel-cases.json`: what both apps' panels work out, and how well names match.

use super::ranking::{Match, Name, fold};
use super::sum::{copied, sum};
use super::units::conversion;
use super::web::{WebSearch, address};

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Cases {
    sums: Vec<(String, Option<String>)>,
    not_sums: Vec<String>,
    conversions: Vec<(String, String, String)>,
    not_conversions: Vec<String>,
    addresses: Vec<(String, String)>,
    not_addresses: Vec<String>,
    matches: Vec<(String, String, Option<String>)>,
}

fn cases() -> Cases {
    serde_json::from_str(include_str!("../../../../shared/panel-cases.json")).expect("the shared cases")
}

#[test]
fn sums() {
    let cases = cases();
    assert!(cases.sums.len() > 30 && cases.not_sums.len() > 25);
    for (typed, answer) in &cases.sums {
        assert_eq!(&sum(typed), answer, "{typed}");
    }
    for typed in &cases.not_sums {
        assert_eq!(sum(typed), None, "{typed:?} is no sum");
    }
    assert_eq!(copied("1,350,000.5"), "1350000.5");
    // Deep, long or huge: nothing, rather than an end to Drawer.
    for typed in ["(".repeat(190), "-".repeat(190) + "1", "√".repeat(190) + "4", "9^".repeat(90) + "9", "9999999999999999999999999999999999+1".into(), "2^1e9".into(), "1".repeat(500)] {
        assert_eq!(sum(&typed), None, "{typed}");
    }
}

#[test]
fn conversions() {
    let cases: &'static Cases = Box::leak(Box::new(cases()));
    assert!(cases.conversions.len() > 20);
    for (typed, number, unit) in &cases.conversions {
        assert_eq!(conversion(typed), Some((number.clone(), unit.as_str())), "{typed}");
    }
    for typed in &cases.not_conversions {
        assert_eq!(conversion(typed), None, "{typed:?} is no conversion");
    }
    assert_eq!(conversion("9999999999999999999999999999 tb in b"), None);
}

#[test]
fn addresses() {
    let cases = cases();
    for (typed, url) in &cases.addresses {
        assert_eq!(address(typed).as_ref(), Some(url), "{typed}");
    }
    for typed in &cases.not_addresses {
        assert_eq!(address(typed), None, "{typed:?} is no address");
    }
    assert_eq!(address("HTTPS://Example.com/A").as_deref(), Some("https://Example.com/A"));
    assert_eq!(address("a.com/\"x").as_deref(), Some("https://a.com/%22x"));
    for typed in ["https://", "http:///x", "a.com:", "a.com:123456", "a.com:80x", "-a.com", "a..com", "\"a.com"] {
        assert_eq!(address(typed), None, "{typed}");
    }
    assert_eq!(WebSearch::Google.url("c++ a&b=100% 微信"), "https://www.google.com/search?q=c%2B%2B%20a%26b%3D100%25%20%E5%BE%AE%E4%BF%A1");
    assert_eq!(serde_json::to_string(&WebSearch::ALL).unwrap(), r#"["google","duckduckgo","bing"]"#, "as the Mac names them");
}

#[test]
fn matches() {
    for (typed, name, how) in cases().matches {
        let expected = how.map(|how| match how.as_str() {
            "whole" => Match::Whole,
            "start" => Match::Start,
            "words" => Match::Words,
            "initials" => Match::Initials,
            "also" => Match::Also,
            "part" => Match::Part,
            other => panic!("{other}?"),
        });
        assert_eq!(Name::new(&[&name], "").matches(&fold(&typed)), expected, "{typed:?} in {name:?}");
    }
}
