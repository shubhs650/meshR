//! crates: meshcheck
//! Checks a mesh file: `meshcheck FILE [INPUT]`. With INPUT, that has to be an Abaqus input file with the same mesh.
//! It exits with 0 if all is valid, 1 if not, and 2 if it can't be read.

use std::io::Read;
use std::process::ExitCode;

use meshcheck::{check, check_with_abaqus};

fn read(path: &str) -> Result<Vec<u8>, ExitCode> {
    let mut text = Vec::new();
    match std::fs::File::open(path).and_then(|mut file| file.read_to_end(&mut text)) {
        Ok(_) => Ok(text),
        Err(error) => {
            eprintln!("{}: {}", path, error);
            Err(ExitCode::from(2))
        }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(code) | Err(code) => code,
    }
}

fn run() -> Result<ExitCode, ExitCode> {
    let args: Vec<String> = std::env::args().collect();
    let found = match &args[..] {
        [_, path] => check(&read(path)?),
        [_, path, input] => check_with_abaqus(&read(path)?, &read(input)?),
        _ => {
            eprintln!("usage: meshcheck FILE [INPUT]");
            return Err(ExitCode::from(2));
        }
    };
    Ok(match found {
        Ok(accepted) => {
            println!("valid\n{}", accepted);
            if args.len() == 3 {
                println!("the input file has the same mesh");
            }
            ExitCode::SUCCESS
        }
        Err(refusals) => {
            println!("refused: {} found", refusals.count);
            for refusal in &refusals.first {
                println!("{}", refusal);
            }
            ExitCode::from(1)
        }
    })
}
