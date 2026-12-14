//! Hardware check: sends the saved DPI, power and polling settings through the app's own
//! worker and prints every update for a while.
//!
//!     cargo run --example hw_check -- [seconds] [--no-write]

use std::sync::mpsc;
use std::time::{Duration, Instant};

use x3::config::{self, Config};
use x3::protocol;
use x3::worker::{self, Update, Write};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let secs = args.iter().find_map(|a| a.parse().ok()).unwrap_or(10);
    let write = !args.iter().any(|a| a == "--no-write");

    let mut c: Config = config::load(&config::config_path()).expect("config readable");
    c.sanitize();
    println!(
        "config: dpi {:?} start {} | sensor {:?} | power {:?} | polling {} Hz",
        c.dpi.stages,
        c.dpi.active + 1,
        c.sensor,
        c.power,
        c.polling.hz
    );

    let (tx, rx) = mpsc::channel();
    let (utx, urx) = async_channel::unbounded();
    std::thread::spawn(move || worker::run(rx, utx));
    if write {
        let dpi = protocol::dpi_report(&c.dpi, &c.sensor).unwrap().to_vec();
        let power = protocol::power_report(&c.power).unwrap().to_vec();
        let polling = protocol::polling_report(&c.polling).unwrap().to_vec();
        for (seq, report) in (1..).zip([dpi, power, polling]) {
            tx.send(Write { seq, report }).unwrap();
        }
    }

    let start = Instant::now();
    let deadline = start + Duration::from_secs(secs);
    let mut failed = false;
    while Instant::now() < deadline {
        match urx.try_recv() {
            Ok(u) => {
                failed |= matches!(u, Update::Rejected { .. } | Update::Unavailable(_));
                println!("{:>6.2}s {u:?}", start.elapsed().as_secs_f32());
            }
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    drop(tx);
    std::process::exit(i32::from(failed));
}
