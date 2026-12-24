//! Tells what looks like a password or key. It is deleted soon after, so when in doubt it isn't one.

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
const KEY_LENGTH: usize = 20;
const PASSWORD_LENGTH: std::ops::RangeInclusive<usize> = 8..=64;
/// Of something that is only letters, digits and usual signs, but in a random order.
const RANDOM_LENGTH: std::ops::RangeInclusive<usize> = 16..=256;
/// Signs that are rare in names, numbers and addresses.
const PASSWORD_SIGNS: &str = "!@#$%^&*+?~|";
/// Of code.
const OPERATORS: [&str; 9] = ["&&", "||", "->", "=>", "==", "!=", "+=", "::", "/"];

pub fn is_secret(text: &str) -> bool {
    let text = text.trim();
    if text.starts_with("-----BEGIN ") && text.contains("PRIVATE KEY") {
        return true;
    }
    // Only if it was copied alone: nobody wants to lose a whole text because of a key in it.
    if !text.bytes().all(|byte| byte.is_ascii_graphic()) {
        return false;
    }
    is_key(text) || is_token(text) || (!is_address(text) && (is_password(text) || is_random(text)))
}

fn is_key(text: &str) -> bool {
    text.len() >= KEY_LENGTH
        && KEYS.iter().any(|start| text.starts_with(start))
        && text.contains(|c: char| c.is_ascii_digit())
        && text.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

/// A JSON web token.
fn is_token(text: &str) -> bool {
    text.starts_with("eyJ") && text.len() > 40 && text.split('.').count() == 3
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
    fn passwords_and_keys_are_found() {
        for (start, rest) in [
            ("Summer", "2024!"),
            ("Tr0ub4dor", "&3"),
            ("xK9#mP2$", "vL5"),
            ("  P@ssw0rd", "123\n"),
            ("sk-", "proj-Ab12Cd34Ef56Gh78Ij90"),
            ("ghp", "_16C7e42F292c6912E7710c838347Ae178B4a"),
            ("AKIA", "IOSFODNN7EXAMPLE"),
            ("eyJhbGciOiJIUzI1NiJ9.", "eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N"),
            ("wJalrXUtnFEMI/K7MDENG/", "bPxRfiCYEXAMPLEKEY1a2B3c4D5e6F"),
            ("aB3xK9mP2vL5", "qR8t"),
            ("-----BEGIN OPENSSH PRIVATE", " KEY-----\nb3BlbnNzaC1r\n-----END"),
        ] {
            assert!(is_secret(&format!("{start}{rest}")), "{start}");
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
            assert!(!is_secret(text), "{text}");
        }
    }
}
