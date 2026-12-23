//! What we rely on in Rattle's Rust dialect and library beyond the basics. `docs/RATTLE-SUPPORT.md` lists it.

use std::collections::{BTreeMap, BinaryHeap, HashMap, VecDeque};
use std::io::{BufWriter, Read, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

trait Surface {
    fn at(&self, u: f64, v: f64) -> [f64; 3];
    fn name(&self) -> String { "surface".to_string() }
}

struct Cylinder(f64);

impl Surface for Cylinder {
    fn at(&self, u: f64, v: f64) -> [f64; 3] { [self.0 * u.cos(), self.0 * u.sin(), v] }
}

fn collections() {
    let mut counts: HashMap<(u32, u32), u32> = HashMap::new();
    for k in 0..1000u32 { *counts.entry((k % 10, k % 7)).or_insert(0) += 1; }
    assert_eq!((counts.len(), counts.values().sum::<u32>()), (70, 1000));
    let mut tree: BTreeMap<&str, Vec<u8>> = BTreeMap::new();
    tree.entry("b").or_default().push(1);
    tree.entry("a").or_default().push(2);
    assert_eq!(tree.keys().copied().collect::<Vec<_>>(), ["a", "b"]);
    let mut heap: BinaryHeap<(u64, u32)> = [(3, 0), (9, 1), (5, 2)].into_iter().collect();
    assert_eq!((heap.pop(), heap.len()), (Some((9, 1)), 2));
    let mut queue: VecDeque<u32> = (0..5).collect();
    queue.rotate_left(2);
    assert_eq!(queue.pop_front(), Some(2));
    let mut floats = vec![3.5, -1.0, 2.25];
    floats.sort_by(f64::total_cmp);
    assert_eq!(floats, [-1.0, 2.25, 3.5]);
}

fn traits_and_closures() {
    let surfaces: Vec<Box<dyn Surface>> = vec![Box::new(Cylinder(2.0))];
    assert_eq!((surfaces[0].at(0.0, 1.0), surfaces[0].name()), ([2.0, 0.0, 1.0], "surface".to_string()));
    let mut sum = 0;
    let mut add = |k: i32| sum += k;
    (0..10).filter(|k| k % 3 == 0).for_each(&mut add);
    assert_eq!(sum, 18);
}

fn numbers() {
    let wide = (1i128 << 100) + 7;
    assert_eq!((wide * -3).to_string(), "-3802951800684688204490109616149");
    assert_eq!(wide.checked_mul(wide), None);
    // Printing and reading give the same number back.
    let mut bits = 0x3ff0_0000_0000_0001u64;
    for _ in 0..20_000 {
        bits = bits.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(1);
        let number = f64::from_bits(bits);
        if number.is_finite() {
            assert_eq!(format!("{:e}", number).parse::<f64>().unwrap().to_bits(), bits);
            assert_eq!(number.to_string().parse::<f64>().unwrap().to_bits(), bits);
        }
    }
    assert_eq!(2f64.sqrt(), std::f64::consts::SQRT_2);
    assert!((1f64.sin() - 0.841_470_984_807_896_5).abs() < 2e-16);
    assert!((1f64.cos() - 0.540_302_305_868_139_8).abs() < 2e-16);
    assert!((1f64.atan2(2.0) - 0.463_647_609_000_806_1).abs() < 1e-16);
    assert_eq!(0.1f64.mul_add(10.0, -1.0), 5.551_115_123_125_783e-17);
}

fn threads() {
    let mut parts = vec![0u64; 8];
    let done = AtomicUsize::new(0);
    thread::scope(|scope| {
        for (k, part) in parts.iter_mut().enumerate() {
            let done = &done;
            scope.spawn(move || {
                *part = (0..=k as u64 * 1000).sum();
                done.fetch_add(1, Ordering::Relaxed);
            });
        }
    });
    assert_eq!((done.load(Ordering::Relaxed), parts[7]), (8, 24_503_500));

    let shared = Arc::new(Mutex::new(Vec::new()));
    let (sender, receiver) = mpsc::channel();
    let workers: Vec<_> = (0..4u32)
        .map(|k| {
            let (shared, sender) = (Arc::clone(&shared), sender.clone());
            thread::spawn(move || {
                if let Ok(mut list) = shared.lock() { list.push(k); }
                let _ = sender.send(k * k);
                k
            })
        })
        .collect();
    drop(sender);
    let mut squares: Vec<u32> = receiver.iter().collect();
    squares.sort_unstable();
    assert_eq!(squares, [0, 1, 4, 9]);
    let mut sum = 0;
    for worker in workers {
        let Ok(k) = worker.join() else { unreachable!() };
        sum += k;
    }
    assert_eq!(sum, 6);
}

fn files() {
    let path = std::env::temp_dir().join(format!("meshr-support-{}", std::process::id()));
    {
        let mut out = BufWriter::new(std::fs::File::create(&path).unwrap());
        for k in 0..100_000u32 { out.write_all(&k.to_le_bytes()).unwrap(); }
        out.flush().unwrap();
    }
    let mut bytes = Vec::new();
    std::fs::File::open(&path).unwrap().read_to_end(&mut bytes).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(bytes.len(), 400_000);
    assert_eq!(u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]), 1);
}

fn main() {
    collections();
    traits_and_closures();
    numbers();
    threads();
    files();
    println!("language and library support: ok");
}
