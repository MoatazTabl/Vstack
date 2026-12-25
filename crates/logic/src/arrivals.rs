//! Keeps copies in the order they were made. An app decides how fast it hands over a copy, so a newer one
//! can be complete before an older one is.

/// More copies than are ever read at the same time.
const MAX: usize = 50;

/// The number and the id of the latest copies that are complete, oldest first.
#[derive(Default)]
pub struct Arrivals(Vec<(u64, String)>);

impl Arrivals {
    /// The copy with this number is complete, and at the top of the list now. Returns the ids of those that
    /// belong above it, in the order in which to move them there.
    pub fn arrived(&mut self, number: u64, id: String) -> Vec<String> {
        // The same text can be copied again: only its latest place counts.
        if self.0.iter().any(|(other, known)| *known == id && *other > number) {
            return self.0.iter().filter(|(other, _)| *other > number).map(|(_, id)| id.clone()).collect();
        }
        self.0.retain(|(_, known)| *known != id);
        let place = self.0.partition_point(|(other, _)| *other < number);
        let newer = self.0[place..].iter().map(|(_, id)| id.clone()).collect();
        self.0.insert(place, (number, id));
        self.0.drain(..self.0.len().saturating_sub(MAX));
        newer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The list, newest first, after copies with these numbers and ids arrived in this order.
    fn list(copies: &[(u64, &str)]) -> String {
        let (mut arrivals, mut list) = (Arrivals::default(), Vec::<String>::new());
        for &(number, id) in copies {
            let newer = arrivals.arrived(number, id.into());
            for id in std::iter::once(id.to_string()).chain(newer) {
                list.retain(|other| *other != id);
                list.insert(0, id);
            }
        }
        list.concat()
    }

    #[test]
    fn copies_are_in_the_order_they_were_made() {
        assert_eq!(list(&[(1, "a"), (2, "b"), (3, "c")]), "cba");
        assert_eq!(list(&[(2, "b"), (1, "a")]), "ba");
        assert_eq!(list(&[(3, "c"), (1, "a"), (4, "d"), (2, "b")]), "dcba");
    }

    #[test]
    fn the_same_copy_again_counts_once() {
        assert_eq!(list(&[(1, "a"), (3, "a"), (2, "b")]), "ab");
        assert_eq!(list(&[(3, "a"), (2, "b"), (1, "a")]), "ab");
    }

    #[test]
    fn only_the_latest_are_remembered() {
        let mut arrivals = Arrivals::default();
        (100..300).for_each(|number| drop(arrivals.arrived(number, number.to_string())));
        assert_eq!(arrivals.0.len(), MAX);
        assert_eq!(arrivals.arrived(1, "old".into()).len(), MAX);
    }
}
