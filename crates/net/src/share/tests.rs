//! Two computers that send to each other, which are both this one.

use std::fs;
use std::io::{BufRead, BufReader, PipeWriter, Write, pipe};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::Duration;

use vstack_logic::share::{End, Order, Told};

use super::save::tests::folder;
use super::serve;

struct Computer {
    orders: Option<PipeWriter>,
    told: Receiver<Told>,
    downloads: PathBuf,
}

impl Computer {
    fn start(name: &str) -> Self {
        let downloads = folder(name);
        let ((from_us, orders), (told, to_us)) = (pipe().unwrap(), pipe().unwrap());
        thread::spawn(move || serve(from_us, Box::new(to_us)));
        let (sender, receiver) = channel();
        thread::spawn(move || {
            for line in BufReader::new(told).lines().map_while(Result::ok) {
                let _ = sender.send(serde_json::from_str(&line).unwrap());
            }
        });
        let mut computer = Self { orders: Some(orders), told: receiver, downloads };
        let (downloads, identity) = (computer.downloads.join("in"), computer.downloads.join("identity"));
        computer.order(&Order::Hello { name: name.into(), identity, downloads, folder: None });
        computer
    }

    fn order(&mut self, order: &Order) {
        writeln!(self.orders.as_ref().unwrap(), "{}", serde_json::to_string(order).unwrap()).unwrap();
    }

    /// The first thing it tells that this knows.
    fn hear<T>(&self, know: impl Fn(Told) -> Option<T>) -> T {
        loop {
            if let Some(known) = know(self.told.recv_timeout(Duration::from_secs(20)).expect("nothing came"))
            {
                return known;
            }
        }
    }

    fn find(&mut self, name: &str) -> String {
        self.order(&Order::Look { on: true });
        let found = self.hear(|told| match told {
            Told::Devices { devices } => {
                devices.into_iter().find(|device| device.name == name).map(|device| device.fingerprint)
            }
            _ => None,
        });
        self.order(&Order::Look { on: false });
        found
    }

    fn send(&mut self, id: u64, to: &str, files: Vec<PathBuf>, text: Option<&str>) {
        self.order(&Order::Send { id, to: to.into(), files, text: text.map(Into::into), pin: None });
    }

    fn asked(&self) -> (u64, Vec<String>, u64, Option<String>) {
        self.hear(|told| match told {
            Told::Asked { id, names, bytes, text, .. } => Some((id, names, bytes, text)),
            _ => None,
        })
    }

    fn ended(&self) -> (End, Vec<PathBuf>) {
        self.hear(|told| if let Told::Ended { how, paths, .. } = told { Some((how, paths)) } else { None })
    }

    /// What is in the folder where things come.
    fn came(&self) -> Vec<String> {
        let folder = fs::read_dir(self.downloads.join("in")).into_iter().flatten().flatten();
        let mut names: Vec<_> = folder.map(|entry| entry.file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }
}

impl Drop for Computer {
    fn drop(&mut self) {
        self.orders = None;
        let _ = fs::remove_dir_all(&self.downloads);
    }
}

fn write(folder: &Path, name: &str, bytes: usize) -> PathBuf {
    let path = folder.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, vec![b'x'; bytes]).unwrap();
    path
}

#[test]
fn files_and_texts_arrive() {
    let (mut one, mut two) = (Computer::start("one"), Computer::start("two"));
    two.order(&Order::Receive { on: true, seconds: None });
    let to = one.find("two");

    // Files and folders, also a large one and an empty one
    let large = write(&one.downloads, "large.bin", 30_000_000);
    write(&one.downloads, "Trip/day 1/a.jpg", 3);
    write(&one.downloads, "Trip/empty", 0);
    one.send(1, &to, vec![large, one.downloads.join("Trip")], None);
    let (id, names, bytes, text) = two.asked();
    assert_eq!(
        (names, bytes, text),
        (vec!["a.jpg".into(), "empty".into(), "large.bin".into()], 30_000_003, None)
    );
    two.order(&Order::Answer { id, accept: true, folder: None });
    assert_eq!(one.ended(), (End::Done, Vec::new()));
    let (how, mut paths) = two.ended();
    paths.sort();
    let folder = two.downloads.join("in");
    assert_eq!((how, paths), (End::Done, vec![folder.join("Trip"), folder.join("large.bin")]));
    assert_eq!(two.came(), ["Trip", "large.bin"]);
    assert_eq!(fs::metadata(folder.join("large.bin")).unwrap().len(), 30_000_000);
    assert_eq!(fs::read(folder.join("Trip/day 1/a.jpg")).unwrap(), b"xxx");

    // A text needs no file
    one.send(2, &to, Vec::new(), Some("مرحبا"));
    let (id, .., text) = two.asked();
    assert_eq!(text.as_deref(), Some("مرحبا"));
    two.order(&Order::Answer { id, accept: true, folder: None });
    assert_eq!((one.ended().0, two.ended().0), (End::Done, End::Done));

    // Except for a long one
    let long = "long ".repeat(10_000);
    one.send(3, &to, Vec::new(), Some(&long));
    let (id, names, _, text) = two.asked();
    assert_eq!((names, text), (vec!["Text.txt".to_string()], None));
    two.order(&Order::Answer { id, accept: true, folder: None });
    assert_eq!((one.ended().0, two.ended().0), (End::Done, End::Done));
    assert_eq!(fs::read_to_string(folder.join("Text.txt")).unwrap(), long);

    // Nothing comes that wasn't accepted
    let file = write(&one.downloads, "no.txt", 5);
    one.send(4, &to, vec![file.clone()], None);
    let (id, ..) = two.asked();
    two.order(&Order::Answer { id, accept: false, folder: None });
    assert_eq!((one.ended().0, two.ended().0), (End::Declined, End::Declined));
    // or that nobody waits for any more
    one.send(5, &to, vec![file.clone()], None);
    two.asked();
    one.order(&Order::Cancel { id: 5 });
    assert_eq!((one.ended().0, two.ended().0), (End::Cancelled, End::Stopped));
    // or while nobody wants anything
    two.order(&Order::Receive { on: false, seconds: None });
    two.hear(|told| matches!(told, Told::Receiving { on: false, .. }).then_some(()));
    one.send(6, &to, vec![file], None);
    assert_eq!(one.ended().0, End::Declined);
    assert_eq!(two.came(), ["Text.txt", "Trip", "large.bin"]);
}

#[test]
fn files_go_where_the_user_wants() {
    let (mut one, mut two) = (Computer::start("from"), Computer::start("into"));
    two.order(&Order::Receive { on: true, seconds: None });
    let to = one.find("into");
    let file = write(&one.downloads, "a.txt", 5);
    let (usual, other) = (two.downloads.join("usual"), two.downloads.join("other"));
    fs::create_dir_all(&usual).unwrap();
    fs::create_dir_all(&other).unwrap();
    let mut came_to = |id, folder: Option<&PathBuf>| {
        one.send(id, &to, vec![file.clone()], None);
        let (id, ..) = two.asked();
        two.order(&Order::Answer { id, accept: true, folder: folder.cloned() });
        assert_eq!(one.ended().0, End::Done);
        two.ended().1
    };
    assert_eq!(came_to(1, Some(&other)), [other.join("a.txt")]);
    let downloads = came_to(2, None)[0].parent().unwrap().to_path_buf();
    assert!(downloads.ends_with("in"), "the folder was only for one of them");
    two.order(&Order::Save { folder: Some(usual.clone()) });
    let mut came_to = |id| {
        one.send(id, &to, vec![file.clone()], None);
        let (id, ..) = two.asked();
        two.order(&Order::Answer { id, accept: true, folder: None });
        assert_eq!(one.ended().0, End::Done);
        two.ended().1
    };
    assert_eq!(came_to(3), [usual.join("a.txt")]);
    fs::remove_dir_all(&usual).unwrap();
    assert_eq!(came_to(4), [downloads.join("a (2).txt")], "it isn't there any more");
}

#[test]
fn half_a_file_is_deleted() {
    let (mut one, mut two) = (Computer::start("sends half"), Computer::start("gets half"));
    two.order(&Order::Receive { on: true, seconds: Some(600) });
    let to = one.find("gets half");
    // So long that it can't be done before it is cancelled. Nothing of it is on the disk.
    let huge = one.downloads.join("huge.bin");
    fs::File::create(&huge).unwrap().set_len(1_000_000_000).unwrap();
    for (number, sender_cancels) in [(1, true), (2, false)] {
        one.send(number, &to, vec![huge.clone()], None);
        let (id, ..) = two.asked();
        two.order(&Order::Answer { id, accept: true, folder: None });
        two.hear(|told| matches!(told, Told::Moving { done, .. } if done > 0).then_some(()));
        if sender_cancels {
            one.order(&Order::Cancel { id: number });
            assert_eq!((one.ended().0, two.ended().0), (End::Cancelled, End::Stopped));
        } else {
            two.order(&Order::Cancel { id });
            assert_eq!((one.ended().0, two.ended().0), (End::Stopped, End::Cancelled));
        }
        // It is deleted by the connection, which has to notice first.
        for _ in 0..50 {
            if two.came().is_empty() {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(two.came(), [""; 0]);
    }
}

#[test]
fn receiving_ends_by_itself() {
    let mut one = Computer::start("ends");
    one.order(&Order::Receive { on: true, seconds: Some(1) });
    let states = [0, 1].map(|_| {
        one.hear(
            |told| if let Told::Receiving { on, until } = told { Some((on, until.is_some())) } else { None },
        )
    });
    assert_eq!(states, [(true, true), (false, false)]);
}
