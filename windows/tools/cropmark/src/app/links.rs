//! `cropmark://<command>` links, so anything that can open a link can start a capture.

use super::commands::Command;

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum LinkAction {
    Run(Command),
    Settings,
    Unknown(String),
}

/// `None` unless the link's scheme is `cropmark:`. The host is case-insensitive and hyphens
/// are ignored, so `cropmark://Last-Area` works.
pub fn parse_link(url: &str) -> Option<LinkAction> {
    let url = url.trim().trim_matches('"');
    let (scheme, rest) = url.split_once(':')?;
    if !scheme.eq_ignore_ascii_case("cropmark") {
        return None;
    }
    let rest = rest.trim_start_matches('/');
    let host: String = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .chars()
        .filter(|c| *c != '-')
        .flat_map(char::to_lowercase)
        .collect();
    if host == "settings" {
        return Some(LinkAction::Settings);
    }
    Some(match Command::ALL.into_iter().find(|c| c.key() == host) {
        Some(c) => LinkAction::Run(c),
        None => LinkAction::Unknown(host),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hosts() {
        assert_eq!(parse_link("cropmark://area"), Some(LinkAction::Run(Command::Area)));
        assert_eq!(parse_link("CROPMARK://Last-Area/"), Some(LinkAction::Run(Command::LastArea)));
        assert_eq!(parse_link("cropmark://fullscreen?x=1"), Some(LinkAction::Run(Command::FullScreen)));
        assert_eq!(parse_link("cropmark://settings"), Some(LinkAction::Settings));
        assert_eq!(parse_link("cropmark://nope"), Some(LinkAction::Unknown("nope".into())));
        assert_eq!(parse_link("https://example.com"), None);
    }

    #[test]
    fn tolerates_missing_slashes() {
        assert_eq!(parse_link("cropmark:text"), Some(LinkAction::Run(Command::Text)));
    }
}
