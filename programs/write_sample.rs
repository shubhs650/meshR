//! crates: samples io
//! Writes a sample mesh in the native format: `write_sample NAME [N]`
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let n: usize = args.get(2).map(|n| n.parse().unwrap()).unwrap_or(4);
    let mesh = match args[1].as_str() {
        "block" => samples::block(n, [1.0, 2.0, 3.0]),
        "hollow_block" => samples::hollow_block(n),
        "cylinder" => samples::cylinder(n),
        "ball" => samples::ball(n),
        "hollow_ball" => samples::hollow_ball(n, 0.9, 2),
        "tube" => samples::tube([8 * n, 1, n], 0.99, 3.0),
        "ring" => samples::ring(n),
        "two_blocks" => samples::two_blocks(n),
        name => panic!("no sample {}", name),
    };
    print!("{}", io::native(&mesh));
}
