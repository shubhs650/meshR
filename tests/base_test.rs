//! crates: arena fault
use arena::{Arena, Id};
use fault::{Fault, NOT_SUPPORTED, Subject};

struct Name(&'static str);

fn main() {
    let mut names: Arena<Name> = Arena::new();
    let a = names.push(Name("a"));
    let b = names.push(Name("b"));
    assert_eq!((names[a].0, names[b].0, names.len()), ("a", "b", 2));
    names[a].0 = "c";
    assert_eq!(names.ids().map(|id| names[id].0).collect::<Vec<_>>(), ["c", "b"]);
    assert!(names.get(Id::new(2)).is_none() && a < b && a == Id::new(0));

    let fault = Fault::not_supported("lofted solids");
    assert_eq!(format!("{}", fault), "not-supported: request: lofted solids");
    let fault = Fault::new(NOT_SUPPORTED, Subject::Face(3), String::from("a torus")).at([0.5, 1.0, -2.0]);
    assert_eq!(format!("{}", fault), "not-supported: face 3 at (0.5, 1, -2): a torus");
    println!("arena, fault: ok");
}
