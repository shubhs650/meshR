//! Which solids and sheets a file has, how often, and where

use std::collections::HashMap;

use fault::{Fault, Reason, Subject};
use geom_api::vector::{Vector, distance, dot, scale};
use geom_shape::Place;
use step_file::{Entity, File, Value};

use crate::entities::{content, get, not_supported, part, reference};
use crate::units::{Units, units_of};

/// The file has nothing that could be meshed.
pub const NO_BODIES: Reason = Reason("no-bodies");

/// One use of a solid or a sheet
pub(crate) struct Found<'a> {
    pub item: &'a Entity,
    pub is_solid: bool,
    /// The name of its product, or an empty one
    pub product: &'a str,
    pub units: Units,
    pub place: Place,
}

/// Bodies in the order of the file, and what was left out
pub(crate) struct Bodies<'a> {
    pub found: Vec<Found<'a>>,
    pub loose_sheets: usize,
}

struct Representation<'a> {
    items: &'a [Value],
    context: u64,
    /// The first of those that share its axes
    group: usize,
}

/// How a representation is placed in another one: by which of its placements goes to which of theirs
struct Link {
    parent: usize,
    child: usize,
    /// The entities of the child's and the parent's placement
    from: u64,
    to: u64,
}

const DEPTH: usize = 50;

struct Walk<'a> {
    file: &'a File,
    all: Vec<Representation<'a>>,
    links: Vec<Link>,
    products: HashMap<usize, &'a str>,
    units: HashMap<u64, Units>,
    found: Vec<Found<'a>>,
}

pub(crate) fn bodies(file: &File) -> Result<Bodies<'_>, Fault> {
    let mut all: Vec<Representation> = Vec::new();
    let mut numbers: HashMap<u64, usize> = HashMap::new();
    for entity in file.entities() {
        let shape = entity.parts.iter().find(|part| part.name.ends_with("SHAPE_REPRESENTATION") && part.values.len() >= 3);
        if let Some([_, Value::List(items), Value::Reference(context), ..]) = shape.map(|part| &part.values[..]) {
            numbers.insert(entity.id, all.len());
            all.push(Representation { items, context: *context, group: all.len() });
        }
    }
    let mut walk = Walk { file, all, links: Vec::new(), products: HashMap::new(), units: HashMap::new(), found: Vec::new() };
    walk.join(&numbers);
    walk.name(&numbers);
    walk.link(&numbers)?;
    let mut is_child = vec![false; walk.all.len()];
    for link in &walk.links {
        is_child[walk.all[link.child].group] = true;
    }
    for group in 0..walk.all.len() {
        if walk.all[group].group == group && !is_child[group] {
            walk.visit(group, Place::HOME, "", 0)?;
        }
    }
    let Walk { found: all, .. } = walk;
    // Several representations of one product may hold the same solid in the same place.
    let mut found: Vec<Found> = Vec::new();
    for one in all {
        let is_same = |other: &Found| {
            let (a, b) = (one.place, other.place);
            let far = distance(a.origin, b.origin) + distance(a.x, b.x) + distance(a.y, b.y) + distance(a.z, b.z);
            one.item.id == other.item.id && far < 1e-9
        };
        if !found.iter().any(is_same) {
            found.push(one);
        }
    }
    found.sort_by_key(|found| found.item.id);
    let sheets = found.iter().filter(|found| !found.is_solid).count();
    let loose_sheets = if sheets < found.len() { sheets } else { 0 };
    if loose_sheets > 0 {
        found.retain(|found| found.is_solid);
    }
    if found.is_empty() {
        let kinds = ["TESSELLATED_SOLID", "TESSELLATED_SHELL", "COMPLEX_TRIANGULATED_FACE", "TRIANGULATED_FACE"];
        let is_tessellated = file.entities().iter().any(|entity| kinds.iter().any(|kind| entity.part(kind).is_some()));
        let detail = if is_tessellated { "the file has triangles in place of surfaces" } else { "the file has no solid and no sheet" };
        return Err(Fault::new(NO_BODIES, Subject::Request, String::from(detail)));
    }
    Ok(Bodies { found, loose_sheets })
}

impl<'a> Walk<'a> {
    /// Gives representations one group if a relation without a placement ties them.
    fn join(&mut self, numbers: &HashMap<u64, usize>) {
        for entity in self.file.entities() {
            if entity.part("REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION").is_some() {
                continue;
            }
            let Some(relation) = part(entity, &["SHAPE_REPRESENTATION_RELATIONSHIP", "REPRESENTATION_RELATIONSHIP"]) else { continue };
            let (Ok(one), Ok(other)) = (relation.reference(2), relation.reference(3)) else { continue };
            let (Some(&one), Some(&other)) = (numbers.get(&one), numbers.get(&other)) else { continue };
            let (a, b) = (self.all[one].group, self.all[other].group);
            for representation in self.all.iter_mut().filter(|representation| representation.group == a.max(b)) {
                representation.group = a.min(b);
            }
        }
    }

    /// From a representation over its product's definition to the product
    fn name(&mut self, numbers: &HashMap<u64, usize>) {
        for entity in self.file.entities() {
            let Some(tie) = part(entity, &["SHAPE_DEFINITION_REPRESENTATION"]) else { continue };
            let (Ok(shape), Ok(representation)) = (tie.reference(0), tie.reference(1)) else { continue };
            let Some(&number) = numbers.get(&representation) else { continue };
            let next = |id: Option<u64>, name: &str, place: usize| part(self.file.get(id?)?, &[name])?.reference(place).ok();
            let definition = next(Some(shape), "PRODUCT_DEFINITION_SHAPE", 2);
            let design = definition.and_then(|id| self.file.get(id)).and_then(|entity| {
                part(entity, &["PRODUCT_DEFINITION", "PRODUCT_DEFINITION_WITH_ASSOCIATED_DOCUMENTS"])?.reference(2).ok()
            });
            let version = design.and_then(|id| self.file.get(id)).and_then(|entity| {
                part(entity, &["PRODUCT_DEFINITION_FORMATION", "PRODUCT_DEFINITION_FORMATION_WITH_SPECIFIED_SOURCE"])?.reference(2).ok()
            });
            if let Some(product) = version.and_then(|id| self.file.get(id)).and_then(|entity| part(entity, &["PRODUCT"])) {
                let name = if product.text(1).is_empty() { product.text(0) } else { product.text(1) };
                self.products.insert(self.all[number].group, name);
            }
        }
    }

    fn link(&mut self, numbers: &HashMap<u64, usize>) -> Result<(), Fault> {
        // The representations of product definitions, to tell the part from the assembly
        let mut owners: HashMap<u64, usize> = HashMap::new();
        // The part's definition for each relation that places it
        let mut parts: HashMap<u64, u64> = HashMap::new();
        for entity in self.file.entities() {
            let definition = |id: u64| part(self.file.get(id)?, &["PRODUCT_DEFINITION_SHAPE"])?.reference(2).ok();
            if let Some(tie) = part(entity, &["SHAPE_DEFINITION_REPRESENTATION"]) {
                if let (Ok(shape), Ok(representation)) = (tie.reference(0), tie.reference(1)) {
                    if let (Some(definition), Some(&number)) = (definition(shape), numbers.get(&representation)) {
                        owners.insert(definition, self.all[number].group);
                    }
                }
            }
            if let Some(tie) = part(entity, &["CONTEXT_DEPENDENT_SHAPE_REPRESENTATION"]) {
                if let (Ok(relation), Ok(shape)) = (tie.reference(0), tie.reference(1)) {
                    let usage = definition(shape).and_then(|id| self.file.get(id));
                    let used = usage.and_then(|usage| part(usage, &["NEXT_ASSEMBLY_USAGE_OCCURRENCE"])?.reference(4).ok());
                    parts.extend(used.map(|used| (relation, used)));
                }
            }
        }
        for entity in self.file.entities() {
            let Some(moved) = part(entity, &["REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION"]) else { continue };
            let relation = part(entity, &["REPRESENTATION_RELATIONSHIP"]).unwrap_or(moved);
            let (one, other) = (relation.reference(2)?, relation.reference(3)?);
            let (Some(&one), Some(&other)) = (numbers.get(&one), numbers.get(&other)) else { continue };
            let operator = get(self.file, moved.reference(moved.len().max(1) - 1)?)?;
            let Some(items) = part(operator, &["ITEM_DEFINED_TRANSFORMATION"]) else {
                return Err(not_supported(operator, "a part that is placed by anything but two sets of axes"));
            };
            let (first, second) = (items.reference(2)?, items.reference(3)?);
            // The first one is the part, unless the products say otherwise.
            let used = parts.get(&entity.id).and_then(|part| owners.get(part));
            let is_second = used == Some(&self.all[other].group) && used != Some(&self.all[one].group);
            self.links.push(if is_second {
                Link { parent: one, child: other, from: second, to: first }
            } else {
                Link { parent: other, child: one, from: first, to: second }
            });
        }
        for parent in 0..self.all.len() {
            for item in self.all[parent].items.iter().filter_map(reference) {
                let entity = get(self.file, item)?;
                let Some(mapped) = part(entity, &["MAPPED_ITEM"]) else { continue };
                let Some(map) = part(get(self.file, mapped.reference(1)?)?, &["REPRESENTATION_MAP"]) else { continue };
                if let Some(&child) = numbers.get(&map.reference(1)?) {
                    self.links.push(Link { parent, child, from: map.reference(0)?, to: mapped.reference(2)? });
                }
            }
        }
        Ok(())
    }

    fn units(&mut self, representation: usize) -> Result<Units, Fault> {
        let context = self.all[representation].context;
        if let Some(units) = self.units.get(&context) {
            return Ok(units.clone());
        }
        let units = units_of(self.file, context)?;
        self.units.insert(context, units.clone());
        Ok(units)
    }

    /// `place` takes the group's axes to those of the model, in metres. `product` is the name of what this is a part of, for groups
    /// without a product of their own.
    fn visit(&mut self, group: usize, place: Place, product: &'a str, depth: usize) -> Result<(), Fault> {
        if depth > DEPTH {
            return Err(Fault::new(crate::CONTENT, Subject::Request, String::from("an assembly is a part of itself")));
        }
        let product = self.products.get(&group).copied().unwrap_or(product);
        for number in (0..self.all.len()).filter(|&number| self.all[number].group == group).collect::<Vec<usize>>() {
            for item in self.all[number].items.iter().filter_map(reference) {
                let entity = get(self.file, item)?;
                let has = |names: &[&str]| part(entity, names).is_some();
                let is_solid = has(&["MANIFOLD_SOLID_BREP", "BREP_WITH_VOIDS", "FACETED_BREP"]);
                if is_solid || has(&["SHELL_BASED_SURFACE_MODEL", "FACE_BASED_SURFACE_MODEL"]) {
                    let units = self.units(number)?;
                    self.found.push(Found { item: entity, is_solid, product, units, place });
                }
            }
        }
        for k in 0..self.links.len() {
            let Link { parent, child, from, to } = self.links[k];
            if self.all[parent].group != group || !self.has_bodies(self.all[child].group, 0) {
                continue;
            }
            let from = placement(self.file, from, self.units(child)?.metres)?;
            let to = placement(self.file, to, self.units(parent)?.metres)?;
            // From the part's axes to the placement's own, to the assembly, to the model
            let moved = |point: Vector| place.point(to.point(from.local(point)));
            let turned = |way: Vector| {
                let own = [dot(way, from.x), dot(way, from.y), dot(way, from.z)];
                place.direction(to.direction(own))
            };
            let [x, y, z] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(turned);
            self.visit(self.all[child].group, Place { origin: moved([0.0; 3]), x, y, z }, product, depth + 1)?;
        }
        Ok(())
    }

    /// Whether a group or its parts hold any. Views and symbols are placed too, in ways that need not be understood.
    fn has_bodies(&self, group: usize, depth: usize) -> bool {
        let names = ["MANIFOLD_SOLID_BREP", "BREP_WITH_VOIDS", "FACETED_BREP", "SHELL_BASED_SURFACE_MODEL", "FACE_BASED_SURFACE_MODEL"];
        let is_body = |item: &Value| reference(item).and_then(|id| self.file.get(id)).is_some_and(|entity| part(entity, &names).is_some());
        depth <= DEPTH
            && (self.all.iter().any(|one| one.group == group && one.items.iter().any(is_body))
                || self.links.iter().any(|link| self.all[link.parent].group == group && self.has_bodies(self.all[link.child].group, depth + 1)))
    }
}

/// With its origin in metres
fn placement(file: &File, id: u64, metres: f64) -> Result<Place, Fault> {
    let entity = get(file, id)?;
    if entity.part("AXIS2_PLACEMENT_3D").is_none() {
        return Err(not_supported(entity, &format!("a part that is placed by a {}", entity.parts[0].name)));
    }
    let shapes = crate::shapes::Shapes { file, size: 1.0, radians: 1.0, place: Place::HOME, uncertainty: 0.0 };
    let place = shapes.placement(id)?;
    if !(metres > 0.0) {
        return Err(content(entity, String::from("its unit of length has no size")));
    }
    Ok(Place { origin: scale(place.origin, metres), ..place })
}
