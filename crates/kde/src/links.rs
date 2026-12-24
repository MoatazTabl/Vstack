//! Web addresses: what to open, and what is only in them to follow people around.

/// In any address. Names that end with `_` are the start of several.
const TRACKERS: &[&str] = &[
    "utm_",
    "mtm_",
    "hsa_",
    "pd_rd_",
    "pf_rd_",
    "pk_campaign",
    "pk_kwd",
    "pk_source",
    "pk_medium",
    "fbclid",
    "gclid",
    "gclsrc",
    "dclid",
    "gbraid",
    "wbraid",
    "gad_source",
    "gad_campaignid",
    "srsltid",
    "msclkid",
    "twclid",
    "ttclid",
    "yclid",
    "ysclid",
    "li_fat_id",
    "igsh",
    "igshid",
    "mc_cid",
    "mc_eid",
    "mkt_tok",
    "vero_id",
    "oly_anon_id",
    "oly_enc_id",
    "_hsenc",
    "_hsmi",
    "__hstc",
    "__hsfp",
    "__hssc",
];
/// Names that mean something else on other sites.
const ON_SITES: &[(&str, &[&str])] = &[
    ("youtube.com", &["si", "pp", "feature"]),
    ("youtu.be", &["si", "feature"]),
    ("spotify.com", &["si"]),
    ("x.com", &["s", "t", "ref_src", "ref_url"]),
    ("twitter.com", &["s", "t", "ref_src", "ref_url"]),
    ("tiktok.com", &["_r", "_t", "is_from_webapp", "sender_device"]),
];

/// What a browser can open. Never anything but a web page.
pub fn address(link: &str) -> Option<String> {
    let link = link.trim();
    if link.is_empty() || link.contains(|c: char| c.is_whitespace() || c.is_control()) {
        None
    } else if link.starts_with("https://") || link.starts_with("http://") {
        Some(link.into())
    } else {
        link.starts_with("www.").then(|| format!("https://{link}"))
    }
}

/// The same address without tracking codes. Everything else stays as it is.
pub fn clean(link: &str) -> String {
    let link = link.trim();
    let (page, end) = link.split_at(link.find('#').unwrap_or(link.len()));
    let Some((page, query)) = page.split_once('?') else { return link.into() };
    let host = host(page);
    let of_site = ON_SITES.iter().filter(|(site, _)| is_on(host, site)).flat_map(|(_, names)| *names);
    let of_site: Vec<&str> = of_site.copied().collect();
    let tracks = |part: &str| {
        let name = part.split('=').next().unwrap_or_default().to_ascii_lowercase();
        let known = |tracker: &str| name == tracker || tracker.ends_with('_') && name.starts_with(tracker);
        TRACKERS.iter().any(|tracker| known(tracker)) || of_site.contains(&name.as_str())
    };
    let kept: Vec<&str> = query.split('&').filter(|part| !tracks(part)).collect();
    let mark = if kept.is_empty() { "" } else { "?" };
    format!("{page}{mark}{}{end}", kept.join("&"))
}

fn host(page: &str) -> &str {
    let rest = page.split_once("://").map_or(page, |(_, rest)| rest);
    let host = rest.split('/').next().unwrap_or_default();
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    host.split(':').next().unwrap_or_default()
}

fn is_on(host: &str, site: &str) -> bool {
    host.strip_suffix(site).is_some_and(|before| before.is_empty() || before.ends_with('.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracking_codes_are_taken_out() {
        for (link, cleaned) in [
            ("https://a.com/b?utm_source=x&id=5&fbclid=y#part", "https://a.com/b?id=5#part"),
            ("https://a.com/b?utm_source=x&UTM_Medium=y", "https://a.com/b"),
            ("https://youtu.be/abc?si=xyz&t=42", "https://youtu.be/abc?t=42"),
            (
                "https://www.youtube.com/watch?v=abc&si=x&feature=shared",
                "https://www.youtube.com/watch?v=abc",
            ),
            ("https://x.com/a/status/1?s=20&t=abc", "https://x.com/a/status/1"),
            // The same names mean something else elsewhere.
            ("https://notx.com/?s=20&t=abc", "https://notx.com/?s=20&t=abc"),
            ("https://a.com/?si=1&utm=2", "https://a.com/?si=1&utm=2"),
            ("https://a.com/?q=a%20b&&x", "https://a.com/?q=a%20b&&x"),
            ("https://a.com/#/route?utm_source=x", "https://a.com/#/route?utm_source=x"),
            ("https://user@x.com:80/?s=1", "https://user@x.com:80/"),
            ("www.a.com/?gclid=1", "www.a.com/"),
        ] {
            assert_eq!(clean(link), cleaned);
        }
    }

    #[test]
    fn only_web_pages_are_opened() {
        assert_eq!(address(" https://a.com/b\n").unwrap(), "https://a.com/b");
        assert_eq!(address("www.a.com").unwrap(), "https://www.a.com");
        for other in ["file:///etc/passwd", "javascript:alert(1)", "https://a.com/ b", "a.com", ""] {
            assert_eq!(address(other), None);
        }
    }
}
