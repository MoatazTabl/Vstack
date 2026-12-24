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

/// Whether this may be a password.
pub fn is_like_password(text: &str) -> bool {
    let text = text.trim();
    // Only if it was copied alone: nobody wants to hide a whole text because of a password in it.
    text.bytes().all(|byte| byte.is_ascii_graphic())
        && !is_address(text)
        && (is_password(text) || is_random(text))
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
            assert!(!is_like_password(text) && !is_key(text), "{text}");
        }
    }
}
