//! Tells what is a password or key. Only what is certain is deleted. The rest is a guess: text alone can't
//! tell whether `sunshine` is a password.

/// Parts of the ids of apps that passwords are copied from, only letters and digits.
const PASSWORD_APPS: [&str; 21] = [
    "1password",
    "onepassword",
    "authenticator",
    "bitwarden",
    "buttercup",
    "dashlane",
    "enpass",
    "goldwarden",
    "keepass",
    "keeperpassword",
    "kwalletmanager",
    "lastpass",
    "nordpass",
    "orggnomeworldsecrets",
    "passwordmanager",
    "passwordsafe",
    "protonpass",
    "qtpass",
    "roboform",
    "seahorse",
    "vaultwarden",
];

/// How the keys of well-known services start.
const KEYS: [&str; 26] = [
    "sk-",
    "sk_live_",
    "sk_test_",
    "rk_live_",
    "whsec_",
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "github_pat_",
    "glpat-",
    "xoxb-",
    "xoxp-",
    "xoxa-",
    "xapp-",
    "AKIA",
    "ASIA",
    "AIza",
    "ya29.",
    "npm_",
    "pypi-",
    "hf_",
    "dop_v1_",
    "shpat_",
    "AGE-SECRET-KEY-",
];
/// Of the random part, without a sign in between.
const KEY_LENGTH: usize = 16;
const PASSWORD_LENGTH: std::ops::RangeInclusive<usize> = 8..=64;
/// Of something that is only letters, digits and usual signs, but in a random order.
const RANDOM_LENGTH: std::ops::RangeInclusive<usize> = 16..=256;
/// Signs that are rare in names, numbers and addresses.
const PASSWORD_SIGNS: &str = "!@#$%^&*+?~|";
/// Of code.
const OPERATORS: [&str; 9] = ["&&", "||", "->", "=>", "==", "!=", "+=", "::", "/"];

/// How the names of variables end that hold a password or token, in capitals.
const SECRET_NAMES: [&str; 6] = ["TOKEN", "SECRET", "PASSWORD", "PASSWD", "PASSPHRASE", "_PASS"];
/// What people write where a password or token has to go.
const PLACEHOLDERS: [&str; 19] = [
    "password",
    "passwd",
    "mypassword",
    "secret",
    "mysecret",
    "token",
    "mytoken",
    "changeme",
    "change-me",
    "change_me",
    "example",
    "placeholder",
    "redacted",
    "todo",
    "none",
    "null",
    "undefined",
    "true",
    "false",
];
/// How the numbers of payment cards start, and how long those are: Visa, Mastercard, American Express, Discover,
/// JCB, Diners Club and UnionPay. Not the 13 digits of old Visa cards: barcodes look the same.
const CARDS: [(std::ops::RangeInclusive<u32>, &[usize]); 13] = [
    (4000..=4999, &[16, 19]),
    (5100..=5599, &[16]),
    (2221..=2720, &[16]),
    (3400..=3499, &[15]),
    (3700..=3799, &[15]),
    (6011..=6011, &[16, 19]),
    (6440..=6599, &[16, 19]),
    (3528..=3589, &[16, 19]),
    (3000..=3059, &[14]),
    (3095..=3095, &[14]),
    (3600..=3699, &[14]),
    (3800..=3999, &[14]),
    (6200..=6299, &[16, 17, 18, 19]),
];

/// The ids of their extensions for Chromium and browsers made from it, from the pages where they are offered.
const PASSWORD_EXTENSIONS: [&str; 10] = [
    "nngceckbapebfimnlniiiahkandclblb", // Bitwarden
    "jbkfoedolllekgbhcbcoahefnbanhhlh", // Bitwarden, for Edge
    "aeblfdkhhhdcdjpifhhbdiojplfjncoa", // 1Password
    "ghmbeldphafepmbegfdlkpapadhbakde", // Proton Pass
    "hdokiejnpimakedhajhdlcegeplioahd", // LastPass
    "fdjamakpfbbddfjaooikfcpapjohcfmg", // Dashlane
    "eiaeiblijfjekdanodkjadfinkhbfgcd", // NordPass
    "bfogiafebfohielmmehodmfbbebbbpei", // Keeper
    "pnlccmojcmeohlpggmfnbbiapkmbliob", // RoboForm
    "kmcfomidfpdkfieipokbalgegidffkal", // Enpass
];

/// Whether copies from this app are passwords. It may be several ids of the same app, and the address of a
/// browser extension.
pub fn is_password_app(id: &str) -> bool {
    let id: String = id.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase();
    PASSWORD_APPS.iter().chain(&PASSWORD_EXTENSIONS).any(|app| id.contains(app))
}

/// Whether this is certainly a key: it has the form that a service or program gives only to those.
pub fn is_key(text: &str) -> bool {
    let text = text.trim();
    if text.starts_with("-----BEGIN ") && text.ends_with("-----") {
        return text.lines().next().is_some_and(|line| line.contains("PRIVATE KEY"));
    }
    is_token(text)
        || KEYS.iter().filter_map(|start| text.strip_prefix(start)).any(|rest| {
            let is_random = |part: &str| {
                let has = |test: fn(&u8) -> bool| part.as_bytes().iter().any(test);
                part.len() >= KEY_LENGTH && has(u8::is_ascii_digit) && has(u8::is_ascii_alphabetic)
            };
            rest.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
                && rest.split(['-', '_', '.']).any(is_random)
        })
}

/// Whether this is a key, or only gives one to a program: in an address, a header or a variable.
pub fn holds_key(text: &str) -> bool {
    is_key(text) || inside(text.trim()).is_some_and(|(value, _)| is_key(value))
}

/// Whether this may be a password, or hold one, or be the number of a payment card.
pub fn is_like_password(text: &str) -> bool {
    let text = text.trim();
    if is_card(text) || inside(text).is_some_and(|(_, is_likely)| is_likely) {
        return true;
    }
    // Only if it was copied alone: nobody wants to hide a whole text because of a password in it.
    text.bytes().all(|byte| byte.is_ascii_graphic())
        && !is_address(text)
        && (is_password(text) || is_random(text))
}

/// What an address, a header or a variable gives as the password or token, and whether it looks like a real one.
/// Only if there is nothing else in the text.
fn inside(text: &str) -> Option<(&str, bool)> {
    if text.contains(['\n', '\r']) {
        return None;
    }
    in_address(text).or_else(|| in_header(text)).or_else(|| in_variable(text))
}

/// `scheme://user:password@host`, or a token instead of the user.
fn in_address(text: &str) -> Option<(&str, bool)> {
    let (scheme, rest) = text.split_once("://")?;
    let is_scheme =
        !scheme.is_empty() && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
    let (login, host) = rest.split(['/', '?', '#']).next()?.rsplit_once('@')?;
    if !is_scheme || host.is_empty() || text.contains(char::is_whitespace) {
        return None;
    }
    let (user, password) = login.split_once(':').unwrap_or((login, ""));
    if is_key(user) {
        return Some((user, true));
    }
    if password.is_empty() {
        Some((user, is_random(user)))
    } else {
        Some((password, !is_placeholder(password)))
    }
}

/// `Authorization: Bearer token`, also without the name.
fn in_header(text: &str) -> Option<(&str, bool)> {
    let text = without_start(text, "authorization:").unwrap_or(text).trim_start();
    let value = without_start(text, "bearer ")?.trim_start();
    let is_token = value.chars().all(|c| c.is_ascii_alphanumeric() || "-._~+/=".contains(c));
    let is_likely = value.len() >= KEY_LENGTH && value.contains(|c: char| c.is_ascii_digit());
    is_token.then(|| (value, is_likely && !is_placeholder(value)))
}

/// `NAME=value`, also with `export`.
fn in_variable(text: &str) -> Option<(&str, bool)> {
    let (name, value) = text.strip_prefix("export ").unwrap_or(text).trim_start().split_once('=')?;
    let is_name = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    let quoted = |quote| value.strip_prefix(quote)?.strip_suffix(quote);
    let value = quoted('"').or_else(|| quoted('\'')).unwrap_or(value);
    if !is_name || value.contains(char::is_whitespace) {
        return None;
    }
    Some(in_address(value).unwrap_or_else(|| (value, is_likely_value(name, value))))
}

fn is_likely_value(name: &str, value: &str) -> bool {
    let has = |test: fn(&u8) -> bool| value.as_bytes().iter().any(test);
    let is_path = value.split('.').all(|part| part.chars().all(|c| c.is_ascii_alphabetic() || c == '_'));
    let is_code = value.ends_with([';', ',']) || value.starts_with('=') || is_call(value);
    if is_placeholder(value) || is_address(value) || is_code || (value.contains('.') && is_path) {
        return false;
    }
    let capitals = name.to_ascii_uppercase();
    if SECRET_NAMES.iter().any(|end| capitals.ends_with(end)) {
        // Code has variables with such names too, but those are small, and they get other variables.
        let least = if has(|byte| !byte.is_ascii_digit()) { 4 } else { 6 };
        return value.len() >= least && (name == capitals || has(u8::is_ascii_digit));
    }
    let is_long = |part: &str| {
        let has = |test: fn(&u8) -> bool| part.as_bytes().iter().any(test);
        part.len() >= KEY_LENGTH && has(u8::is_ascii_digit) && has(u8::is_ascii_alphabetic)
    };
    is_password(value)
        || is_random(value)
        || (capitals.ends_with("KEY") && value.split(|c: char| !c.is_ascii_alphanumeric()).any(is_long))
}

fn is_placeholder(value: &str) -> bool {
    let value = value.to_ascii_lowercase();
    let first = value.chars().next();
    let is_name = |rest: &str| rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    PLACEHOLDERS.contains(&value.as_str())
        || value.starts_with("your")
        || value.ends_with("here")
        || value.starts_with(['<', '{', '['])
        || value.contains("${")
        || value.contains("{{")
        || value.strip_prefix('$').is_some_and(|rest| rest.starts_with('(') || is_name(rest))
        || value.chars().all(|c| Some(c) == first)
}

/// Without a start in small letters, however it is written here.
fn without_start<'a>(text: &'a str, start: &str) -> Option<&'a str> {
    let (first, rest) = text.split_at_checked(start.len())?;
    first.eq_ignore_ascii_case(start).then_some(rest)
}

/// The number of a payment card, in one piece or in groups. Its last digit confirms the others (Luhn).
fn is_card(text: &str) -> bool {
    let sign = if text.contains('-') { '-' } else { ' ' };
    let groups: Vec<&str> = text.split(sign).collect();
    let is_grouped =
        groups.len() == 1 || (groups[0].len() == 4 && groups.iter().all(|group| group.len() >= 2));
    let digits: Vec<u32> = groups.concat().chars().map_while(|c| c.to_digit(10)).collect();
    if !is_grouped || digits.len() != groups.concat().len() || digits.len() < 14 {
        return false;
    }
    let start = digits[..4].iter().fold(0, |number, digit| number * 10 + digit);
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(place, digit)| match place % 2 {
            0 => *digit,
            _ => digit * 2 / 10 + digit * 2 % 10,
        })
        .sum();
    CARDS.iter().any(|(starts, lengths)| starts.contains(&start) && lengths.contains(&digits.len()))
        && sum.is_multiple_of(10)
}

/// A JSON web token.
fn is_token(text: &str) -> bool {
    let is_part = |part: &str| {
        part.len() >= KEY_LENGTH && part.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))
    };
    text.starts_with("eyJ") && text.split('.').count() == 3 && text.split('.').all(is_part)
}

/// Of a page, a file or a person.
fn is_address(text: &str) -> bool {
    let is_mail = text.split_once('@').is_some_and(|(name, host)| {
        !name.is_empty()
            && host.contains('.')
            && host.chars().all(|c| c.is_ascii_alphanumeric() || ".-".contains(c))
    });
    is_mail || text.contains("://") || text.contains(":\\") || text.starts_with(['/', '~', '.'])
}

/// Letters of both sizes, a digit, and a sign that hardly anything else has.
fn is_password(text: &str) -> bool {
    // A tag, a color, a variable or somebody's name may start with one.
    let rest = text.trim_start_matches(['#', '@', '$']);
    PASSWORD_LENGTH.contains(&text.len())
        && is_mixed(text)
        && rest.contains(|c| PASSWORD_SIGNS.contains(c))
        && !is_call(text)
        && !OPERATORS.iter().any(|operator| text.contains(operator))
}

/// Whether capitals, digits and signs are all over the place.
fn is_random(text: &str) -> bool {
    let class = |c: &u8| (c.is_ascii_lowercase(), c.is_ascii_uppercase(), c.is_ascii_digit());
    let changes = text.as_bytes().windows(2).filter(|pair| class(&pair[0]) != class(&pair[1])).count();
    RANDOM_LENGTH.contains(&text.len())
        && is_mixed(text)
        && text.chars().all(|c| c.is_ascii_alphanumeric() || "-_+/=".contains(c))
        && changes * 2 >= text.len()
}

fn is_mixed(text: &str) -> bool {
    let has = |test: fn(&u8) -> bool| text.as_bytes().iter().any(test);
    has(u8::is_ascii_lowercase) && has(u8::is_ascii_uppercase) && has(u8::is_ascii_digit)
}

/// Code with brackets.
fn is_call(text: &str) -> bool {
    [('(', ')'), ('[', ']'), ('{', '}'), ('<', '>')]
        .iter()
        .any(|(open, close)| text.find(*open).is_some_and(|start| text[start..].contains(*close)))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Made up, and in two parts: tools that look for leaked keys would report them.
    #[test]
    fn keys_are_certain() {
        for (start, rest) in [
            ("sk-", "proj-Ab12Cd34Ef56Gh78Ij90"),
            ("ghp", "_16C7e42F292c6912E7710c838347Ae178B4a"),
            (" AKIA", "IOSFODNN7EXAMPLE\n"),
            ("dop_v1", "_0123456789abcdef0123456789abcdef"),
            ("eyJhbGciOiJIUzI1NiJ9.", "eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N"),
            ("-----BEGIN OPENSSH PRIVATE", " KEY-----\nb3BlbnNzaC1r\n-----END OPENSSH PRIVATE KEY-----\n"),
        ] {
            assert!(is_key(&format!("{start}{rest}")), "{start}");
        }
        for text in [
            "",
            "Summer2024!",
            "sk-fading-circle-delay-number-12",
            "npm_config_cache_directory_2",
            "hf_model_name_with_version_2024",
            "AKIA",
            "eyJ.a.b",
            "-----BEGIN PUBLIC KEY-----\nab\n-----END PUBLIC KEY-----",
            "-----BEGIN OPENSSH PRIVATE KEY----- is how such a file starts",
            "let Key1 = \"sk-proj-Ab12Cd34Ef56Gh78Ij90\";",
        ] {
            assert!(!is_key(text), "{text}");
        }
    }

    #[test]
    fn password_managers_are_known() {
        for id in [
            "org.keepassxc.KeePassXC",
            "1Password",
            "com.onepassword.OnePassword",
            "Bitwarden bitwarden.desktop",
            "me.proton.Pass proton-pass",
            "org.gnome.World.Secrets",
            "org.kde.kwalletmanager",
            "chromium chrome-extension://nngceckbapebfimnlniiiahkandclblb",
        ] {
            assert!(is_password_app(id), "{id}");
        }
        for id in ["", "org.kde.kwrite", "firefox", "org.gnome.Nautilus", "code", "chrome-extension://abcd"] {
            assert!(!is_password_app(id), "{id}");
        }
    }

    #[test]
    fn passwords_are_guessed() {
        for (start, rest) in [
            ("Summer", "2024!"),
            ("Tr0ub4dor", "&3"),
            ("xK9#mP2$", "vL5"),
            ("  P@ssw0rd", "123\n"),
            ("wJalrXUtnFEMI/K7MDENG/", "bPxRfiCYEXAMPLEKEY1a2B3c4D5e6F"),
            ("aB3xK9mP2vL5", "qR8t"),
        ] {
            assert!(is_like_password(&format!("{start}{rest}")), "{start}");
        }
    }

    /// Made up, and only put together here.
    fn key() -> String {
        ["gh", "p_16C7e42F292c6912E7710c838347Ae178B4a"].concat()
    }

    #[test]
    fn keys_are_found_inside_addresses_headers_and_variables() {
        let token = ["eyJhbGciOiJIUzI1NiJ9.", "eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N"].concat();
        for key in [key(), token] {
            for text in [
                format!("https://{key}@github.com/a/b.git"),
                format!("https://x-access-token:{key}@github.com/a/b.git"),
                format!("https://{key}:x-oauth-basic@github.com/a/b.git"),
                format!("Authorization: Bearer {key}"),
                format!("authorization:bearer {key}\n"),
                format!("Bearer {key}"),
                format!("export GITHUB_TOKEN={key}"),
                format!("GITHUB_TOKEN=\"{key}\""),
                format!("anything='{key}'"),
            ] {
                assert!(holds_key(&text), "{text}");
            }
            for text in [
                format!("curl -H \"Authorization: Bearer {key}\" https://example.com"),
                format!("GITHUB_TOKEN={key}\nPORT=80"),
                format!("GITHUB_TOKEN={key} cargo run"),
                format!("let token = \"{key}\";"),
                format!("My token is {key}"),
            ] {
                assert!(!holds_key(&text) && !is_like_password(&text), "{text}");
            }
        }
    }

    #[test]
    fn what_holds_a_password_is_a_guess() {
        let visa = ["4111 1111", " 1111 1111"].concat();
        for text in [
            "postgres://user:pass@host/db",
            "redis://:hunter2@localhost:6379",
            "mongodb+srv://admin:Xy7%21k@cluster0.example.net/?retryWrites=true",
            "https://aB3xK9mP2vL5qR8t@example.com/a.git",
            "Authorization: Bearer 5d41402abc4b2a76b9719d911017c592",
            "bearer de305d54-75b4-431b-adb2-eb6b9e546014",
            "export DB_PASSWORD=sunshine",
            "DB_PASS='correct-horse'",
            "client_secret=ab12cd34",
            "API_KEY=5d41402abc4b2a76b9719d911017c592",
            "LOGIN=Summer2024!",
            "DATABASE_URL=postgres://user:pass@host/db",
            &visa,
            &visa.replace(' ', "-"),
            &visa.replace(' ', ""),
            "3782 822463 10005",
            "5555555555554444",
            "2223003122003222",
            "6011111111111117",
            "3530111333300000",
            "30569309025904",
        ] {
            assert!(is_like_password(text), "{text}");
            assert!(!holds_key(text), "only a guess, or it would be deleted: {text}");
        }
    }

    #[test]
    fn what_only_looks_like_that_is_not() {
        for text in [
            // Addresses
            "https://example.com",
            "https://user@example.com/a.git",
            "ssh://git@github.com/a/b.git",
            "git@github.com:a/b.git",
            "https://example.com:8080/a:b@c",
            "https://medium.com/@someone/a-post-1234",
            "user:password@localhost",
            "postgres://user:password@localhost/db",
            "postgres://user:${DB_PASSWORD}@host/db",
            "postgres://user:$DB_PASSWORD@host/db",
            "postgres://user:<password>@host/db",
            "postgres://user:****@host/db",
            "https://user:your-token@example.com",
            // Headers
            "Bearer",
            "Bearer bonds",
            "Bearer token",
            "Bearer ${TOKEN}",
            "Bearer $TOKEN",
            "Bearer <token>",
            "Authorization: Bearer YOUR_TOKEN_2_GOES_HERE",
            "Authorization: Bearer",
            // Variables
            "${TOKEN}",
            "TOKEN=${TOKEN}",
            "TOKEN=$TOKEN",
            "TOKEN=",
            "export TOKEN=\"\"",
            "PASSWORD=password",
            "PASSWORD=changeme",
            "PASSWORD=xxxxxxxx",
            "SHOW_PASSWORD=true",
            "MAX_TOKENS=4096",
            "MIN_PASSWORD=12",
            "PATH=/usr/bin",
            "export PATH=/usr/bin:/bin",
            "export PATH=$HOME/.local/bin:$PATH",
            "EDITOR=vim",
            "RUST_LOG=debug",
            "PORT=8080",
            "PRIMARY_KEY=user_id",
            "CACHE_KEY=linux-x64-node-22",
            "COMMIT=5d41402abc4b2a76b9719d911017c592",
            "SITE_URL=https://example.com/a",
            "token=getToken();",
            "token=self.token",
            "password=password",
            "secret=other",
            "a==b",
            // Numbers
            "4111 1111 1111 1112", // the last digit is wrong
            "1234567890123456",    // an order
            "4006381333931",       // a barcode
            "9999 9999 9999 9995", // no card starts like that
            "4 1 1 1 1 1 1 1 1 1 1 1 1 1 1 1",
            "+20 100 123 4567",
            "+49 30 1234567890",
            "01001234567",
            "DE89 3704 0044 0532 0130 00",
            "EG380019000500000000263180002",
            "1798202015305",
            "1798202015305123",
            "20261225101500",
            "2026-12-25 10:15:00",
            "490154203237518", // a phone's own number (IMEI)
            "978-3-16-148410-0",
        ] {
            assert!(!is_like_password(text) && !holds_key(text), "{text}");
        }
    }

    #[test]
    fn everyday_copies_are_not() {
        for text in [
            "",
            "hello",
            "Hello World 2024!",
            "مرحبا123Aa!",
            "https://Example.com/a?B=1&c=D2",
            "www.Example.com/Path1?x=Y2",
            "Someone.Else1@example.com",
            "/home/User1/File!2.txt",
            "C:\\Users\\Me1\\A!b",
            "~/Projects/Vstack2",
            "Report-Final_2024.pdf",
            "IMG_20240102_Aa.JPG",
            "iPhone15ProMax",
            "#HelloWorld2024",
            "#FFaa00",
            "@SomeUser123",
            "$HomeFolder1",
            "de305d54-75b4-431b-adb2-eb6b9e546014",
            "5d41402abc4b2a76b9719d911017c592",
            "a00fdd3",
            "2026-12-24T10:15:00Z",
            "v1.2.3-RC1",
            "+49 (0)30 1234567",
            "Vec::<u8>::new()",
            "self.Items1[i]!=B2",
            "f(X1,Y2,g(Z3),h!)",
            "getElementById",
            "MyComponent2Props",
            "let Key1 = \"sk-proj-Ab12Cd34Ef56Gh78Ij90\";",
            "sk-learn-is-a-python-library",
        ] {
            assert!(!is_like_password(text) && !holds_key(text), "{text}");
        }
    }
}
