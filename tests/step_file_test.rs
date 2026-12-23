//! crates: fault step_file
//! Reads STEP text that is right in many ways, and refuses text that is broken in many ways.
//!
//! With files as arguments, it breaks those: `step_file_test FILE...`

use fault::Subject;
use step_file::{Entity, File, Part, SYNTAX, Value};

fn wrapped(data: &str) -> String {
    format!("ISO-10303-21;\nHEADER;\nFILE_NAME('a','b');\nENDSEC;\nDATA;\n{}\nENDSEC;\nEND-ISO-10303-21;\n", data)
}

fn read(data: &str) -> File {
    File::read(wrapped(data).as_bytes()).unwrap_or_else(|fault| panic!("{:?} is refused: {}", data, fault))
}

/// The values of the one entity in the text
fn values(list: &str) -> Vec<Value> {
    let file = read(&format!("#1=A({});", list));
    file.entities()[0].parts[0].values.clone()
}

fn text(content: &str) -> Value {
    Value::Text(String::from(content))
}

fn values_are_read() {
    use Value::*;
    assert_eq!(values(""), []);
    assert_eq!(values("$,*, #7 ,.T.,\"0A1\""), [Missing, Derived, Reference(7), Name("T".into()), Binary("0A1".into())]);
    assert_eq!(values("1,-1,+1,0007,-0"), [1, -1, 1, 7, 0].map(Integer));
    assert_eq!(values("1.,-1.5,2.E-3,1.5e+2,+.25E1"), [1.0, -1.5, 2e-3, 150.0, 2.5].map(Real));
    assert_eq!(values("9223372036854775807"), [Integer(i64::MAX)]);
    assert_eq!(values("(1,(2)),()"), [List(vec![Integer(1), List(vec![Integer(2)])]), List(vec![])]);
    let measure = Part { name: "LENGTH_MEASURE".into(), values: vec![Real(1.5)] };
    assert_eq!(values("LENGTH_MEASURE(1.5)"), [Typed(measure)]);
    // The nearest double, and not one beside it
    assert_eq!(values("0.1,2.2250738585072014E-308,1.7976931348623157E308"), [0.1, f64::MIN_POSITIVE, f64::MAX].map(Real));
}

fn strings_are_read() {
    let cases = [
        ("''", ""), ("'a b'", "a b"), ("'it''s'", "it's"), ("''''", "'"), ("'a;#1=B();'", "a;#1=B();"), ("'/* no */'", "/* no */"),
        (r"'\X\E9\X\DF'", "éß"), (r"'\X2\00E903B1\X0\x'", "éαx"), (r"'\X2\D83DDE00\X0\'", "😀"), (r"'\X4\0001F600\X0\'", "😀"),
        (r"'\S\i'", "é"), (r"'\PA\\S\i'", "é"), (r"'\\X\\'", r"\X\"), (r"'C:\parts\new'", r"C:\parts\new"), ("'a\r\nb\nc'", "abc"),
        ("'Ø 50 é'", "Ø 50 é"),
    ];
    for (from, to) in cases {
        assert_eq!(values(from), [text(to)], "{}", from);
    }
    // Latin-1, as older programs write it
    let mut bytes = wrapped("#1=A('?');").into_bytes();
    let place = bytes.iter().position(|&byte| byte == b'?').unwrap();
    bytes[place] = 0xE9;
    assert_eq!(File::read(&bytes).unwrap().entities()[0].parts[0].values, [text("é")]);
}

fn entities_are_read() {
    let file = read("/* #9=NO(); */ #20 = CIRCLE ( 'c' , #3 , 2. ) ;\n#3\n=\npoint(());\n#5=(B_CURVE(2,(#3)) CURVE() !OWN_1($));");
    let ids: Vec<(u64, u32)> = file.entities().iter().map(|entity| (entity.id, entity.line)).collect();
    assert_eq!(ids, [(20, 6), (3, 7), (5, 10)]);
    let names = |entity: &Entity| entity.parts.iter().map(|part| part.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(file.get(3).unwrap()), ["POINT"]);
    assert_eq!(names(file.get(5).unwrap()), ["B_CURVE", "CURVE", "!OWN_1"]);
    assert_eq!(file.get(5).unwrap().part("B_CURVE").unwrap().values[0], Value::Integer(2));
    assert_eq!((file.get(4), file.get(5).unwrap().part("LINE")), (None, None));
    assert_eq!(file.header, [Entity {
        id: 0, line: 3, parts: vec![Part { name: "FILE_NAME".into(), values: vec![text("a"), text("b")] }],
    }]);
}

fn sections_are_read() {
    let start = "\u{FEFF}ISO-10303-21; HEADER; ENDSEC;";
    let good = [
        "DATA; #1=A(); ENDSEC;",
        "DATA('x',('y')); #1=A(); ENDSEC; DATA; #2=B(); ENDSEC; END-ISO-10303-21; and more",
        "ANCHOR; <a>=#1; ENDSEC; REFERENCE; #7=<b#c>; <x>='ENDSEC;'; ENDSEC; DATA; #1=A(); ENDSEC; SIGNATURE; q/+= ENDSEC;",
    ];
    for (text, count) in good.iter().zip([1, 2, 1]) {
        let file = File::read(format!("{}{}", start, text).as_bytes()).unwrap_or_else(|fault| panic!("{}: {}", text, fault));
        assert_eq!(file.entities().len(), count, "{}", text);
    }
}

fn broken_text_is_refused() {
    let whole = [
        ("", 1), ("solid cube", 1), ("ISO-10303-21;", 1), ("ISO-10303-21;\nHEADER;\nENDSEC;", 3), ("ISO-10303-21;\n\nTAIL;", 3),
        ("ISO-10303-21; DATA; #1=A();", 1), ("ISO-10303-21; REFERENCE;\n#1=<a>;", 2), ("ISO-10303-21; DATA; ENDSEC", 1),
        ("ISO-10303-21; DATA; /* ENDSEC;", 1),
    ];
    let deep = format!("#1=A({}1{});", "(".repeat(101), ")".repeat(101));
    let data = [
        "#1=A()", "#1 A();", "1=A();", "#=A();", "#1=();", "#1=;", "#1=A(;", "#1=A(1 2);", "#1=A(1,);", "#1=A(,1);", "#1=A(.T);",
        "#1=A(..);", "#1=A('x);", "#1=A(\"0G\");", "#1=A(1.5.2);", "#1=A(1E);", "#1=A(-);", "#1=A(1E999);", "#1=A(9223372036854775808);",
        "#1=A(1-2);", "#1=A(#);", "#1=A(#99999999999999999999);", r"#1=A('\X\G1');", r"#1=A('\X2\00E9');", r"#1=A('\X2\00E\X0\');",
        "#1=A(%);", "#1=A();#1=B();", "#1=A())\n;", &deep,
    ];
    let texts = whole.iter().map(|&(text, line)| (String::from(text), Some(line))).chain(data.iter().map(|data| (wrapped(data), None)));
    for (text, line) in texts {
        let fault = File::read(text.as_bytes()).err().unwrap_or_else(|| panic!("this is accepted: {}", text));
        let Subject::Line(at) = fault.subject else { panic!("{} has no line", fault) };
        assert_eq!(fault.reason, SYNTAX, "{}", fault);
        assert!(line.is_none_or(|line| line == at) && at >= 1 && at as usize <= text.lines().count().max(1), "{}: {}", text, fault);
    }
    let late = File::read(wrapped("#1=A();\n\n#2=B('a\nb',\n1 2);").as_bytes()).unwrap_err();
    assert_eq!((late.subject, late.detail.as_str()), (Subject::Line(10), "`2);` stands where `,` or `)` should be"));
}

/// Cuts and changes a file in many places. It may be read or refused, but nothing else may happen.
fn no_text_does_harm(bytes: &[u8], times: usize) -> (usize, usize) {
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    let mut random = |below: usize| {
        state = state.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(0x1405_7B7E_F767_814F);
        (state >> 33) as usize % below
    };
    let signs = b"()#=;,'$*.\\/\"&E0-\n\xFF";
    let (mut read, mut refused) = (0, 0);
    for _ in 0..times {
        let mut changed = bytes.to_vec();
        let at = random(changed.len());
        match random(4) {
            0 => changed.truncate(at),
            1 => { changed.remove(at); }
            2 => changed.insert(at, signs[random(signs.len())]),
            _ => changed[at] = signs[random(signs.len())],
        }
        match File::read(&changed) {
            Ok(_) => read += 1,
            Err(fault) => {
                assert_eq!(fault.reason, SYNTAX);
                refused += 1;
            }
        }
    }
    (read, refused)
}

fn main() {
    let files: Vec<String> = std::env::args().skip(1).collect();
    for path in &files {
        let (read, refused) = no_text_does_harm(&std::fs::read(path).expect("the file can be read"), 200);
        println!("{}: {} changed texts read, {} refused", path, read, refused);
    }
    if !files.is_empty() {
        return;
    }
    values_are_read();
    strings_are_read();
    entities_are_read();
    sections_are_read();
    broken_text_is_refused();
    let sample = wrapped("#20=CIRCLE('c\\X2\\00E9\\X0\\''s',#3,2.);\n#5=(B(2,(#3,.T.)) C() D($,*,\"0F\"));/* x */#3=P((0.,1.E-3,-2));");
    let (read, refused) = no_text_does_harm(sample.as_bytes(), 20_000);
    println!("ok: of 20,000 changed texts {} are read and {} refused", read, refused);
}
