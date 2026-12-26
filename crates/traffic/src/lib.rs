//! Which apps use the network on Windows. That only tells administrators, so a small program asks for it:
//! `vstack-traffic`, which Windows starts after the user allowed it. That is remembered, see `saved.rs`.
//!
//! Vstack makes a pipe, and the helper connects to it. Every line from Vstack is a question, and the answer is a line
//! with the paths of all programs and what they received and sent. The helper takes nothing else, and ends when the
//! pipe does. Only TCP: Windows doesn't count UDP for a program without watching every packet.

#[cfg(windows)]
mod client;
#[cfg(windows)]
mod counter;
#[cfg(windows)]
mod name;
#[cfg(windows)]
mod saved;
#[cfg(any(windows, test))]
mod task;

#[cfg(windows)]
pub use client::Helper;
#[cfg(windows)]
pub use counter::answer_questions;
#[cfg(windows)]
pub use name::name_of;
#[cfg(windows)]
pub use saved::{remember, saved_pipe};

/// The path of a program, and the bytes that it received and sent since the helper began.
pub type Used = (String, u64, u64);

/// The pipe with this number. The helper gets nothing but the number, so it can't be told to open anything else.
pub fn pipe(number: &str) -> Option<String> {
    let is_number =
        !number.is_empty() && number.len() <= 20 && number.bytes().all(|byte| byte.is_ascii_digit());
    is_number.then(|| format!(r"\\.\pipe\vstack-traffic-{number}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_number_names_a_pipe() {
        assert_eq!(
            pipe("18446744073709551615").as_deref(),
            Some(r"\\.\pipe\vstack-traffic-18446744073709551615")
        );
        for other in ["", "1 2", r"..\1", "-1", "184467440737095516150", "a"] {
            assert_eq!(pipe(other), None);
        }
    }
}
