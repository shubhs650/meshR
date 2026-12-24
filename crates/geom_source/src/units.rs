//! What the numbers of a representation mean

use fault::Fault;
use step_file::{Entity, File};

use crate::entities::{Part, content, get, not_supported, part};

/// Of one context
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Units {
    /// Metres in its unit of length, and what that is called
    pub metres: f64,
    pub name: String,
    /// Radians in its unit of angle
    pub radians: f64,
    /// How exact the file says it is, in its unit of length
    pub uncertainty: Option<f64>,
}

enum Dimension {
    Length,
    Angle,
    Other,
}

/// The units of a representation's context. The file has to have them.
pub(crate) fn units_of(file: &File, context: u64) -> Result<Units, Fault> {
    let entity = get(file, context)?;
    let Some(assigned) = part(entity, &["GLOBAL_UNIT_ASSIGNED_CONTEXT"]) else {
        return Err(content(entity, String::from("the context has no units")));
    };
    // In a complex entity the part has only its own value.
    let place = assigned.len().max(1) - 1;
    let (mut length, mut radians) = (None, None);
    for unit in assigned.references(place)? {
        let entity = get(file, unit)?;
        match size_of(file, entity, 0)? {
            (Dimension::Length, size, name) => length = Some((size, name)),
            (Dimension::Angle, size, _) => radians = Some(size),
            (Dimension::Other, ..) => {}
        }
    }
    let Some((metres, name)) = length else { return Err(content(entity, String::from("the context has no unit of length"))) };
    let radians = radians.ok_or_else(|| content(entity, String::from("the context has no unit of angle")))?;
    let mut uncertainty = None;
    if let Some(assigned) = part(entity, &["GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT"]) {
        for id in assigned.references(assigned.len().max(1) - 1)? {
            if let Some(measure) = part(get(file, id)?, &["UNCERTAINTY_MEASURE_WITH_UNIT", "MEASURE_WITH_UNIT"]) {
                if let (Ok(value), Ok(unit)) = (measure.real(0), measure.reference(1)) {
                    if let (Dimension::Length, size, _) = size_of(file, get(file, unit)?, 0)? {
                        uncertainty = Some(value * size / metres);
                    }
                }
            }
        }
    }
    Ok(Units { metres, name, radians, uncertainty })
}

/// In metres or radians
fn size_of(file: &File, unit: &Entity, depth: u32) -> Result<(Dimension, f64, String), Fault> {
    let has = |name: &str| unit.part(name).is_some();
    let dimension = if has("LENGTH_UNIT") {
        Dimension::Length
    } else if has("PLANE_ANGLE_UNIT") {
        Dimension::Angle
    } else {
        Dimension::Other
    };
    if matches!(dimension, Dimension::Other) {
        return Ok((dimension, 1.0, String::new()));
    }
    let wrong = |what: &str| content(unit, String::from(what));
    if let Some(si) = part(unit, &["SI_UNIT"]) {
        let name = |place: usize| if let Ok(step_file::Value::Name(name)) = si.value(place) { name.as_str() } else { "" };
        // The dimensions come first if the entity isn't a complex one.
        let first = si.len().max(2) - 2;
        let prefixes = [
            ("", 1.0, ""), ("KILO", 1e3, "k"), ("DECI", 1e-1, "d"), ("CENTI", 1e-2, "c"), ("MILLI", 1e-3, "m"),
            ("MICRO", 1e-6, "u"), ("NANO", 1e-9, "n"),
        ];
        let prefix = prefixes.iter().find(|prefix| prefix.0 == name(first)).ok_or_else(|| wrong("its prefix isn't known"))?;
        return match (dimension, name(first + 1)) {
            (Dimension::Length, "METRE") => Ok((Dimension::Length, prefix.1, format!("{}m", prefix.2))),
            (Dimension::Angle, "RADIAN") => Ok((Dimension::Angle, prefix.1, String::from("rad"))),
            _ => Err(wrong("it isn't a unit of its kind")),
        };
    }
    let Some(conversion) = part(unit, &["CONVERSION_BASED_UNIT"]) else {
        return Err(not_supported(unit, "a unit that is neither of SI nor converted"));
    };
    if depth > 8 {
        return Err(wrong("its conversion never ends"));
    }
    let factor = get(file, conversion.reference(1)?)?;
    let measure: Part = part(factor, &["LENGTH_MEASURE_WITH_UNIT", "PLANE_ANGLE_MEASURE_WITH_UNIT", "MEASURE_WITH_UNIT"])
        .ok_or_else(|| wrong("it has no factor"))?;
    let (_, base, _) = size_of(file, get(file, measure.reference(1)?)?, depth + 1)?;
    let size = measure.real(0)? * base;
    if !(size > 0.0 && size.is_finite()) {
        return Err(wrong("its factor isn't positive"));
    }
    let name = match conversion.text(0).to_ascii_uppercase().as_str() {
        "INCH" | "INCHES" => String::from("in"),
        "MILLIMETRE" | "MILLIMETER" => String::from("mm"),
        "FOOT" | "FEET" => String::from("ft"),
        other => other.to_ascii_lowercase(),
    };
    // A name doesn't matter, and a factor does. Not all files write an inch exactly.
    Ok((dimension, size, name))
}
