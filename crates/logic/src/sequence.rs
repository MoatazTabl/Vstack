//! Several copies that are pasted one after another, for example to fill in a form.

use vstack_ipc::Item;

#[derive(Default)]
pub struct Sequence {
    /// What is left, in order.
    left: Vec<Item>,
    /// How many were pasted before.
    pasted: usize,
    /// The number of the offer that waits on the clipboard, if it was started. They only grow, so late
    /// news about an earlier one can be told apart.
    offer: Option<u64>,
    offers: u64,
}

impl Sequence {
    pub fn len(&self) -> usize {
        self.left.len()
    }

    pub fn is_empty(&self) -> bool {
        self.left.is_empty()
    }

    pub fn is_running(&self) -> bool {
        self.offer.is_some()
    }

    /// The place of an item, from 1, or 0 if it isn't in there.
    pub fn place(&self, id: &str) -> usize {
        self.left.iter().position(|item| item.id == id).map_or(0, |index| self.pasted + index + 1)
    }

    /// What is left, in the order it will be pasted.
    pub fn left(&self) -> &[Item] {
        &self.left
    }

    /// The next one, its place, and how many there are with those that were pasted.
    pub fn next(&self) -> Option<(&Item, usize, usize)> {
        self.left.first().map(|item| (item, self.pasted + 1, self.pasted + self.left.len()))
    }

    /// Add an item at the end, or take it out.
    pub fn toggle(&mut self, item: Item) {
        if self.place(&item.id) > 0 {
            self.keep(|other| other.id != item.id);
        } else {
            self.left.push(item);
        }
    }

    pub fn keep(&mut self, test: impl Fn(&Item) -> bool) {
        self.left.retain(test);
        if self.left.is_empty() {
            self.cancel();
        }
    }

    /// The contents of an item from the full history arrived.
    pub fn complete(&mut self, item: &Item) {
        self.left.iter_mut().filter(|other| other.id == item.id).for_each(|other| *other = item.clone());
    }

    /// Put the next one on the clipboard, with this number.
    pub fn offer(&mut self) -> Option<(u64, Item)> {
        let item = self.left.first()?.clone();
        self.offers += 1;
        self.offer = Some(self.offers);
        Some((self.offers, item))
    }

    /// The offer with this number was pasted. Returns the item, or none if that is old news.
    pub fn pasted(&mut self, offer: u64) -> Option<Item> {
        if self.offer != Some(offer) || self.left.is_empty() {
            return None;
        }
        self.pasted += 1;
        self.offer = None;
        Some(self.left.remove(0))
    }

    /// Whether this offer is the one that waits on the clipboard.
    pub fn is_waiting(&self, offer: u64) -> bool {
        self.offer == Some(offer)
    }

    pub fn cancel(&mut self) {
        *self = Self { offers: self.offers, ..Self::default() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str) -> Item {
        Item { id: id.into(), text: id.into(), pinned: false, formats: Vec::new(), large: Vec::new() }
    }

    fn sequence(ids: &str) -> Sequence {
        let mut sequence = Sequence::default();
        ids.split(' ').for_each(|id| sequence.toggle(item(id)));
        sequence
    }

    #[test]
    fn pastes_one_after_another() {
        let mut order = sequence("a b c");
        let (first, offered) = order.offer().unwrap();
        assert_eq!((offered.id.as_str(), order.is_running()), ("a", true));
        assert_eq!(order.pasted(first).unwrap().id, "a");
        assert!(order.pasted(first).is_none(), "one paste reads several formats");
        let (second, _) = order.offer().unwrap();
        assert!(order.pasted(first).is_none() && !order.is_waiting(first), "old news");
        let (next, place, all) = order.next().unwrap();
        assert_eq!((next.id.as_str(), place, all), ("b", 2, 3));
        assert_eq!(order.left().iter().map(|item| &item.id[..]).collect::<Vec<_>>(), ["b", "c"]);
        order.toggle(item("d"));
        assert_eq!((order.place("b"), order.place("d"), order.place("a")), (2, 4, 0));
        order.pasted(second).unwrap();
        for id in ["c", "d"] {
            let (number, _) = order.offer().unwrap();
            assert_eq!(order.pasted(number).unwrap().id, id);
        }
        assert!(order.next().is_none() && order.offer().is_none());
    }

    #[test]
    fn items_can_be_taken_out_again() {
        let mut order = sequence("a b c a");
        assert_eq!((order.place("b"), order.place("c"), order.len()), (1, 2, 2));
        let (number, _) = order.offer().unwrap();
        order.keep(|item| item.id == "x");
        assert!(!order.is_running() && !order.is_waiting(number) && order.pasted(number).is_none());
        order.toggle(item("z"));
        assert_eq!(order.place("z"), 1, "starts from 1 again");
        assert!(order.offer().unwrap().0 > number);
    }
}
