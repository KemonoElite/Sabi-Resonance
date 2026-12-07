//! Which URLs stay inside Sabi Resonance and how outgoing links are cleaned.

use url::Url;

/// The address Sabi Resonance opens when it isn't started from a link.
pub const HOME_URL: &str = "https://open.spotify.com/";

/// The sign-in page, opened on the very first launch. After signing in the
/// player sends the user on to [`HOME_URL`] (the `continue` parameter).
pub const LOGIN_URL: &str = "https://accounts.spotify.com/login?continue=https%3A%2F%2Fopen.spotify.com%2F";

/// Where to open when Sabi Resonance isn't started from a link: the sign-in
/// page on the first launch after install, the player's home page after that.
pub fn start_url(first_run: bool) -> &'static str {
    if first_run {
        LOGIN_URL
    } else {
        HOME_URL
    }
}

/// The user agent to send, or `""` to keep GeckoView's own Firefox one for the
/// mobile or desktop mode (Firefox is a browser the web player supports).
///
/// The Android side applies whatever this returns, so this is the one place to
/// change if a page ever needs a specific user agent.
pub fn user_agent(_desktop: bool) -> &'static str {
    ""
}

/// What to do with a main-frame navigation.
#[derive(Debug, PartialEq, Eq)]
pub enum Navigation {
    /// Load it in the app.
    Allow,
    /// Cancel it and hand this (cleaned) URL to another app.
    OpenExternal(String),
    /// Cancel it and do nothing.
    Block,
}

/// Domains whose pages load inside the app (the domain and every subdomain).
const INTERNAL_DOMAINS: &[&str] = &["spotify.com"];

/// Exact hosts of the "Continue with …" sign-in providers the player offers.
/// Without these the redirect to the provider would open in the browser and
/// the sign-in could never come back to the app.
const SIGN_IN_HOSTS: &[&str] =
    &["accounts.google.com", "appleid.apple.com", "facebook.com", "www.facebook.com", "m.facebook.com"];

/// True for pages that should load inside the app.
///
/// This checks the host, so a URL that merely *contains* the player's domain
/// (for example in a query string) is not internal.
pub fn is_internal(url: &Url) -> bool {
    if !matches!(url.scheme(), "http" | "https") {
        return false;
    }
    // The url crate lowercases hosts of http(s) URLs while parsing.
    let Some(host) = url.host_str() else {
        return false;
    };
    INTERNAL_DOMAINS.iter().any(|domain| is_on_domain(host, domain)) || SIGN_IN_HOSTS.contains(&host)
}

/// `host` is `domain` or one of its subdomains.
fn is_on_domain(host: &str, domain: &str) -> bool {
    host.strip_suffix(domain).is_some_and(|prefix| prefix.is_empty() || prefix.ends_with('.'))
}

/// Decides what happens when the page navigates to `url`.
pub fn classify(url: &Url) -> Navigation {
    if is_internal(url) {
        return Navigation::Allow;
    }
    match url.scheme() {
        // The engine's own pages.
        "about" => Navigation::Allow,
        // Nothing useful to open in another app.
        "blob" | "data" | "javascript" => Navigation::Block,
        // Everything else (other sites, `mailto:`, app-scheme links) goes to
        // whichever app handles it.
        _ => Navigation::OpenExternal(strip_tracking(url.as_str())),
    }
}

/// True for query parameters that only exist to track clicks.
fn is_tracking_param(name: &str) -> bool {
    name == "fbclid" || name == "gclid" || name.starts_with("utm_")
}

/// Removes click-tracking parameters (`fbclid`, `gclid`, `utm_*`) from a link
/// that is about to open in another app. Links without any, and links that
/// can't be parsed, are returned unchanged.
pub fn strip_tracking(link: &str) -> String {
    let Ok(mut url) = Url::parse(link) else {
        return link.to_owned();
    };
    if !url.query_pairs().any(|(name, _)| is_tracking_param(&name)) {
        return link.to_owned();
    }
    let kept: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(name, _)| !is_tracking_param(name))
        .map(|(name, value)| (name.into_owned(), value.into_owned()))
        .collect();
    if kept.is_empty() {
        url.set_query(None);
    } else {
        url.query_pairs_mut().clear().extend_pairs(kept);
    }
    url.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nav(s: &str) -> Navigation {
        classify(&Url::parse(s).unwrap())
    }

    #[test]
    fn player_pages_are_internal() {
        for u in [
            "https://open.spotify.com/",
            "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M?si=abc",
            "https://accounts.spotify.com/en/login",
            "https://www.spotify.com/account/overview/",
            "https://spotify.com/",
            "https://OPEN.Spotify.COM/",
        ] {
            assert_eq!(nav(u), Navigation::Allow, "{u}");
        }
    }

    #[test]
    fn first_launch_opens_the_login_page_then_home() {
        assert_eq!(start_url(true), LOGIN_URL);
        assert_eq!(start_url(false), HOME_URL);
        // The login page must load inside the app, and come back to the player.
        let login = Url::parse(LOGIN_URL).unwrap();
        assert_eq!(login.host_str(), Some("accounts.spotify.com"));
        assert_eq!(classify(&login), Navigation::Allow);
        let back: Vec<_> = login.query_pairs().filter(|(k, _)| k == "continue").collect();
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].1, HOME_URL);
    }

    #[test]
    fn sign_in_providers_are_internal() {
        for u in [
            "https://accounts.google.com/o/oauth2/v2/auth?client_id=x",
            "https://appleid.apple.com/auth/authorize?client_id=x",
            "https://www.facebook.com/login.php?next=x",
            "https://m.facebook.com/dialog/oauth",
        ] {
            assert_eq!(nav(u), Navigation::Allow, "{u}");
        }
    }

    #[test]
    fn lookalike_and_unrelated_hosts_are_external() {
        for u in [
            "https://evilspotify.com/",
            "https://notspotify.com/",
            "https://spotify.com.evil.example/",
            "https://example.com/?r=https://open.spotify.com/",
            "https://mail.google.com/",
            "https://www.apple.com/",
            "https://evilfacebook.com/",
        ] {
            assert!(!is_internal(&Url::parse(u).unwrap()), "{u}");
        }
    }

    #[test]
    fn external_links_lose_tracking_parameters() {
        let link = "https://example.com/a?x=1&utm_source=s&fbclid=abc&gclid=g";
        assert_eq!(nav(link), Navigation::OpenExternal("https://example.com/a?x=1".into()));
    }

    #[test]
    fn strips_only_tracking_parameters() {
        assert_eq!(strip_tracking("https://example.com/p?fbclid=1"), "https://example.com/p");
        assert_eq!(strip_tracking("https://example.com/p?utm_medium=a&utm_term=b"), "https://example.com/p");
        assert_eq!(strip_tracking("https://example.com/p?a=b%20c&fbclid=1#top"), "https://example.com/p?a=b+c#top");
        // The player's own share token (`si`) is not tracking.
        assert_eq!(strip_tracking("https://example.com/p?si=1&q=x"), "https://example.com/p?si=1&q=x");
    }

    #[test]
    fn links_without_tracking_are_not_re_encoded() {
        assert_eq!(strip_tracking("https://example.com/p?q=a%20b"), "https://example.com/p?q=a%20b");
    }

    #[test]
    fn non_web_schemes() {
        assert_eq!(nav("about:blank"), Navigation::Allow);
        assert_eq!(nav("blob:https://open.spotify.com/123"), Navigation::Block);
        assert_eq!(nav("mailto:a@b.c"), Navigation::OpenExternal("mailto:a@b.c".into()));
        assert_eq!(
            nav("spotify:track:4uLU6hMCjMI75M1A2tKUQC"),
            Navigation::OpenExternal("spotify:track:4uLU6hMCjMI75M1A2tKUQC".into())
        );
    }

    #[test]
    fn bad_input_is_returned_unchanged() {
        assert_eq!(strip_tracking("not a url"), "not a url");
    }

    #[test]
    fn no_user_agent_override() {
        assert_eq!(user_agent(false), "");
        assert_eq!(user_agent(true), "");
    }
}
