//! Where Drawer's panel searches the web (Settings › General › Drawer's panel), and what's an
//! address. Pure.

/// Its name is in settings and `.drawer` files, and synced with Macs: don't rename one.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WebSearch {
    #[default]
    Google,
    DuckDuckGo,
    Bing,
}

impl WebSearch {
    pub const ALL: [WebSearch; 3] = [WebSearch::Google, WebSearch::DuckDuckGo, WebSearch::Bing];

    pub fn title(self) -> &'static str {
        match self {
            WebSearch::Google => "Google",
            WebSearch::DuckDuckGo => "DuckDuckGo",
            WebSearch::Bing => "Bing",
        }
    }

    pub fn url(self, text: &str) -> String {
        let mut url = String::from(match self {
            WebSearch::Google => "https://www.google.com/search?q=",
            WebSearch::DuckDuckGo => "https://duckduckgo.com/?q=",
            WebSearch::Bing => "https://www.bing.com/search?q=",
        });
        for b in text.bytes() {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                url.push(b as char);
            } else {
                url.push_str(&format!("%{b:02X}"));
            }
        }
        url
    }
}

const ENDINGS: [&str; 21] =
    ["com", "org", "net", "edu", "gov", "mil", "int", "info", "biz", "app", "dev", "cloud", "site", "online", "store", "shop", "blog", "tech", "page", "wiki", "xyz"];
/// `readme.md` and `main.rs` are files, though some countries have those endings.
const FILES: [&str; 22] = ["md", "rs", "py", "sh", "pl", "ps", "cc", "so", "js", "ts", "go", "kt", "hs", "ml", "mm", "rb", "vb", "cs", "db", "gz", "xz", "bz"];

/// The address `text` is, if it's one: `github.com/cch340`, `https://…`, `localhost:3000`.
pub fn address(text: &str) -> Option<String> {
    let text = text.trim();
    if text.chars().any(char::is_whitespace) {
        return None;
    }
    // It ends up on a browser's command line.
    let safe = text.replace('"', "%22");
    let small = text.to_ascii_lowercase();
    if let Some((scheme @ ("http" | "https"), rest)) = small.split_once("://") {
        return (!rest.is_empty() && !rest.starts_with('/')).then(|| format!("{scheme}{}", &safe[scheme.len()..]));
    }
    let host_end = small.find([':', '/', '?', '#']).unwrap_or(small.len());
    let (host, after) = small.split_at(host_end);
    if let Some(port) = after.strip_prefix(':') {
        let digits = port.bytes().take_while(u8::is_ascii_digit).count();
        if !(1..=5).contains(&digits) || !(port.len() == digits || port[digits..].starts_with(['/', '?', '#'])) {
            return None;
        }
    }
    let labels: Vec<&str> = host.split('.').collect();
    let is_ip = labels.len() == 4 && labels.iter().all(|l| (1..=3).contains(&l.len()) && l.bytes().all(|b| b.is_ascii_digit()));
    if host == "localhost" || is_ip {
        return Some(format!("http://{safe}"));
    }
    let (ending, names) = labels.split_last()?;
    let is_name = |l: &&str| !l.is_empty() && !l.starts_with('-') && !l.ends_with('-') && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    if names.is_empty() || !names.iter().all(is_name) || ending.len() < 2 || !ending.bytes().all(|b| b.is_ascii_lowercase()) {
        return None;
    }
    let known = if ending.len() == 2 { !FILES.contains(ending) } else { ENDINGS.contains(ending) };
    (known || host.starts_with("www.")).then(|| format!("https://{safe}"))
}
