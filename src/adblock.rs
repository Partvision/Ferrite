//! Strict request blocking with Brave's adblock-rust engine and the full public filter lists.
//! Only network rules are kept, and the compiled rules are cached so a normal start just maps them in.

use std::{
    fs,
    path::Path,
    time::Duration,
};

pub use ::adblock::Engine;
use ::adblock::{
    FilterSet,
    lists::{ParseOptions, RuleTypes},
    request::Request,
};

const LISTS: [(&str, &str); 4] = [
    ("easylist", "https://easylist.to/easylist/easylist.txt"),
    ("easyprivacy", "https://easylist.to/easylist/easyprivacy.txt"),
    ("ublock-filters", "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/filters.txt"),
    ("ublock-privacy", "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/privacy.txt"),
];
const REFRESH_AFTER: Duration = Duration::from_secs(7 * 24 * 60 * 60);
// Sign-in and vault traffic for the password manager must never be filtered.
const PROTECTED: [&str; 2] = ["proton.me", "protonmail.com"];

/// Used only until the full lists are ready, such as on the very first start.
const HOSTS: &[&str] = &[
    "2mdn.net",
    "33across.com",
    "3lift.com",
    "adcolony.com",
    "adform.net",
    "adition.com",
    "adnxs.com",
    "adroll.com",
    "ads-twitter.com",
    "ads.linkedin.com",
    "ads.pinterest.com",
    "ads.reddit.com",
    "ads.tiktok.com",
    "ads.yahoo.com",
    "adsafeprotected.com",
    "adservice.google.com",
    "adsrvr.org",
    "adtechus.com",
    "advertising.com",
    "amazon-adsystem.com",
    "bat.bing.com",
    "bidswitch.net",
    "bluekai.com",
    "casalemedia.com",
    "contextweb.com",
    "criteo.com",
    "criteo.net",
    "doubleclick.net",
    "doubleverify.com",
    "exoclick.com",
    "exosrv.com",
    "googleadservices.com",
    "googlesyndication.com",
    "gumgum.com",
    "indexww.com",
    "inmobi.com",
    "juicyads.com",
    "krxd.net",
    "lijit.com",
    "media.net",
    "mgid.com",
    "moatads.com",
    "mookie1.com",
    "openx.net",
    "outbrain.com",
    "popads.net",
    "popcash.net",
    "propellerads.com",
    "pubmatic.com",
    "quantserve.com",
    "revcontent.com",
    "rlcdn.com",
    "rubiconproject.com",
    "scorecardresearch.com",
    "serving-sys.com",
    "sharethrough.com",
    "smartadserver.com",
    "sovrn.com",
    "spotxchange.com",
    "springserve.com",
    "taboola.com",
    "teads.tv",
    "trafficjunky.net",
    "turn.com",
    "unityads.unity3d.com",
    "yieldmo.com",
    "zedo.com",
];

fn host_of(url: &str) -> Option<String> {
    let (_, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    let host = host.split(':').next()?;
    Some(host.trim_end_matches('.').to_ascii_lowercase())
}

fn on_domain(host: &str, domain: &str) -> bool {
    host.strip_suffix(domain).is_some_and(|before| before.is_empty() || before.ends_with('.'))
}

fn blocks(url: &str) -> bool {
    host_of(url).is_some_and(|host| HOSTS.iter().any(|ad| on_domain(&host, ad)))
}

fn is_protected(url: &str) -> bool {
    host_of(url).is_some_and(|host| PROTECTED.iter().any(|domain| on_domain(&host, domain)))
}

/// Decides one request. `page` is the address of the tab's page and `kind` the request's type.
pub fn should_block(filters: Option<&Engine>, url: &str, page: &str, kind: &str, method: &str) -> bool {
    let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) || is_protected(url) || is_protected(page) {
        return false;
    }
    match (filters, Request::new(url, page, kind, method)) {
        (Some(engine), Ok(request)) => engine.check_network_request(&request).should_block(),
        _ => blocks(url),
    }
}

// A captive portal or error page must never replace a good list.
fn looks_like_list(text: &str) -> bool {
    text.len() > 1000 && text.trim_start().starts_with(['[', '!'])
}

/// The rules compiled last time, if they still load, so blocking is strict from the first page.
/// The saved rules, unread: the window reads them once when it takes them in. Rules that turn
/// out damaged are removed there, so the next start builds them again.
pub fn cached(folder: &Path) -> Option<Vec<u8>> {
    fs::read(folder.join("filters.dat")).ok().filter(|bytes| !bytes.is_empty())
}

/// True when the saved rules are missing or a week old.
pub fn needs_refresh(folder: &Path) -> bool {
    let age = fs::metadata(folder.join("filters.dat")).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
    !age.is_some_and(|age| age < REFRESH_AFTER)
}

/// Downloads the lists and compiles them; with no download and rules already in use, it changes nothing.
// shortcut: lists refresh only at start, a timer would help a window left open for weeks.
pub fn refresh(folder: &Path, have_rules: bool) -> Result<Vec<u8>, String> {
    fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let cache = folder.join("filters.dat");
    let mut fetched = 0;
    for (name, url) in LISTS {
        let path = folder.join(format!("{name}.txt"));
        let part = path.with_extension("part");
        if crate::passwords::fetch(url, &part).is_ok()
            && fs::read_to_string(&part).is_ok_and(|text| looks_like_list(&text))
            && fs::rename(&part, &path).is_ok()
        {
            fetched += 1;
        } else {
            let _ = fs::remove_file(&part);
        }
    }
    if fetched == 0 && have_rules {
        return Err("the filter lists could not be downloaded".into());
    }

    let mut set = FilterSet::new(false);
    let options = ParseOptions { rule_types: RuleTypes::NetworkOnly, ..ParseOptions::default() };
    let mut lists = 0;
    for (name, _) in LISTS {
        if let Ok(text) = fs::read_to_string(folder.join(format!("{name}.txt"))) {
            set.add_filter_list(text, options);
            lists += 1;
        }
    }
    if lists == 0 {
        return Err("the filter lists could not be downloaded".into());
    }
    let bytes = Engine::new_with_filter_set(set).serialize();
    crate::saved::write_text(&cache, &bytes).map_err(|e| e.to_string())?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_ad_hosts_and_their_subdomains() {
        assert!(blocks("https://doubleclick.net/x"));
        assert!(blocks("https://securepubads.g.doubleclick.net/tag/js/gpt.js"));
        assert!(blocks("https://AD.DOUBLECLICK.NET:443/x?y=1"));
        assert!(blocks("http://ads.pinterest.com./pixel"));
    }

    #[test]
    fn leaves_lookalikes_and_mentions_alone() {
        assert!(!blocks("https://notdoubleclick.net/"));
        assert!(!blocks("https://example.com/doubleclick.net/ad.js"));
        assert!(!blocks("https://example.com/?u=https://doubleclick.net/"));
        assert!(!blocks("https://doubleclick.net@example.com/"));
        assert!(!blocks("https://doubleclick.net.example.com/"));
    }

    fn engine() -> Engine {
        let mut set = FilterSet::new(false);
        let rules = "! test\n||tracker.example^$third-party\n@@||tracker.example/needed.js\n/banner-ad.\n||images.example^$image\n||proton.me^";
        set.add_filter_list(rules.to_string(), ParseOptions { rule_types: RuleTypes::NetworkOnly, ..ParseOptions::default() });
        Engine::new_with_filter_set(set)
    }

    #[test]
    fn full_rules_decide_by_party_type_and_exception() {
        let e = engine();
        let page = "https://news.example/story";
        let check = |url, kind| should_block(Some(&e), url, page, kind, "GET");
        assert!(check("https://tracker.example/t.js", "script"));
        assert!(!check("https://tracker.example/needed.js", "script"));
        assert!(check("https://cdn.example/banner-ad.png", "image"));
        assert!(check("https://images.example/a.png", "image"));
        assert!(!check("https://images.example/a.js", "script"));
        assert!(!should_block(Some(&e), "https://tracker.example/t.js", "https://tracker.example/", "script", "GET"));
    }

    #[test]
    fn exceptions_in_the_lists_beat_the_starter_list() {
        let mut set = FilterSet::new(false);
        set.add_filter_list("@@||doubleclick.net/ok.js\n||doubleclick.net^".to_string(), ParseOptions::default());
        let e = Engine::new_with_filter_set(set);
        assert!(!should_block(Some(&e), "https://doubleclick.net/ok.js", "https://a.example/", "script", "GET"));
    }

    #[test]
    fn starter_list_works_until_the_lists_load() {
        assert!(should_block(None, "https://ad.doubleclick.net/x", "https://a.example/", "script", "GET"));
        assert!(!should_block(None, "https://a.example/x.js", "https://a.example/", "script", "GET"));
    }

    #[test]
    fn password_manager_and_local_pages_are_never_filtered() {
        let e = engine();
        assert!(!should_block(Some(&e), "https://account.proton.me/api/x", "https://a.example/", "xhr", "POST"));
        assert!(!should_block(Some(&e), "https://tracker.example/t.js", "https://pass.proton.me/", "script", "GET"));
        assert!(!should_block(Some(&e), "blob:https://tracker.example/1", "https://a.example/", "script", "GET"));
        assert!(!should_block(Some(&e), "chrome-extension://abc/banner-ad.png", "https://a.example/", "image", "GET"));
    }

    #[test]
    fn compiled_rules_survive_saving() {
        let mut restored = Engine::default();
        restored.deserialize(&engine().serialize()).unwrap();
        assert!(should_block(Some(&restored), "https://tracker.example/t.js", "https://a.example/", "script", "GET"));
        assert!(Engine::default().deserialize(b"not a rules file").is_err());
    }

    #[test]
    fn saved_rules_load_without_waiting_for_a_download() {
        let folder = std::env::temp_dir().join(format!("ferrite-filters-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        assert!(cached(&folder).is_none() && needs_refresh(&folder));
        fs::write(folder.join("filters.dat"), b"").unwrap();
        assert!(cached(&folder).is_none());
        fs::write(folder.join("filters.dat"), engine().serialize()).unwrap();
        assert!(cached(&folder).is_some() && !needs_refresh(&folder));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn an_error_page_is_not_a_filter_list() {
        assert!(!looks_like_list(&format!("<!doctype html>{}", "x".repeat(2000))));
        assert!(!looks_like_list("! too short"));
        assert!(looks_like_list(&format!("[Adblock Plus 2.0]\n{}", "||a.example^\n".repeat(200))));
        assert!(looks_like_list(&format!("! Title: x\n{}", "||a.example^\n".repeat(200))));
    }

    #[test]
    fn never_lists_sign_in_or_password_services() {
        for host in ["accounts.google.com", "account.proton.me", "pass.proton.me", "login.microsoftonline.com"] {
            assert!(!blocks(&format!("https://{host}/")), "{host}");
        }
    }
}
