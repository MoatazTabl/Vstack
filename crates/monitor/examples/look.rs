//! Prints what the system page would show, and how long it took: cargo run -p vstack-monitor --example look
use std::time::{Duration, Instant};

use vstack_monitor::{Monitor, View, app_of, show};

fn main() {
    let begin = Instant::now();
    let mut monitor = Monitor::new(Box::new(app_of));
    println!("started in {:?}", begin.elapsed());
    for _ in 0..5 {
        let begin = Instant::now();
        let reading = monitor.read();
        let read = begin.elapsed();
        let shown = show(&reading, &View::default(), None, 0);
        println!("read in {read:?}, all in {:?}", begin.elapsed());
        if std::env::args().nth(1).is_some() {
            println!("{shown:#}");
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}
