"""Writes shapes as STEP files. The shapes are plain lists of vertices, edges and faces, so a test can also write what no CAD program would.

A curve is ("line",), ("ray", point, direction), ("trimmed", ellipse, from, to), ("circle", centre, axis, x, radius), ("ellipse", centre, axis, x, a, b) or ("spline", degree, points, knots, weights).
A surface is ("plane", origin, normal, x), ("cylinder", origin, axis, x, radius), ("cone", origin, axis, x, radius, half angle),
("sphere", origin, axis, x, radius), ("torus", origin, axis, x, major, minor), ("spline", degrees, net, knots, weights),
("swept", curve, vector) or ("turned", curve, origin, axis). Knots are written out in full, each as often as it counts. Angles are radians.
"""

import math
from dataclasses import dataclass, field, replace

import numpy as np

X, Y, Z = (1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 0.0, 1.0)


def add(a, b, by=1.0):
    return tuple(x + by * y for x, y in zip(a, b))


def dot(a, b):
    return sum(x * y for x, y in zip(a, b))


def cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def unit(a):
    size = math.sqrt(dot(a, a))
    return tuple(x / size for x in a)


def across(a):
    """Some direction square to another one"""
    return unit(cross(a, min((X, Y, Z), key=lambda axis: abs(dot(a, axis)))))


@dataclass
class Edge:
    """From one vertex to another, along its curve"""
    ends: tuple
    curve: tuple = ("line",)


@dataclass
class Face:
    """Its loops are lists of (edge, whether along it) with the face on their left seen from outside, or ("vertex", v) for one point."""
    surface: tuple
    loops: list
    # Whether the surface's normal points out
    same: bool = True
    name: str = ""
    # Vertices less edges plus faces of the open face. Only one without loops needs it.
    euler: int | None = None


@dataclass
class Shape:
    points: list = field(default_factory=list)
    edges: list = field(default_factory=list)
    faces: list = field(default_factory=list)
    # Lists of faces: the outside, and then one for each cavity
    shells: list = field(default_factory=list)
    kind: str = "solid"
    name: str = "part"
    # What is known of it: volume and area of a solid, area of a sheet
    volume: float | None = None
    area: float | None = None
    is_curved: bool = False

    def vertex(self, point):
        self.points.append(tuple(map(float, point)))
        return len(self.points) - 1

    def edge(self, a, b, curve=("line",)):
        self.edges.append(Edge((a, b), curve))
        return len(self.edges) - 1

    def face(self, surface, loops, same=True, name="", euler=None):
        self.faces.append(Face(surface, loops, same, name, euler))
        return len(self.faces) - 1

    def close(self):
        """Takes all faces as the only shell"""
        self.shells = [list(range(len(self.faces)))]
        return self

    def connect(self):
        """Makes a shell of the faces of each closed piece of the surface, with the widest one first"""
        parent = list(range(len(self.faces)))

        def root(k):
            while parent[k] != k:
                parent[k] = parent[parent[k]]
                k = parent[k]
            return k
        first, pieces = {}, {}
        for number, face in enumerate(self.faces):
            for loop in face.loops:
                for edge, _ in loop if loop[0] != "vertex" else ():
                    parent[root(number)] = root(first.setdefault(edge, number))
        for number in range(len(self.faces)):
            pieces.setdefault(root(number), []).append(number)

        def start(piece):
            steps = [step for face in piece for loop in self.faces[face].loops if loop[0] != "vertex" for step in loop]
            return min(self.points[end][0] for edge, _ in steps for end in self.edges[edge].ends)
        self.shells = sorted(pieces.values(), key=start)
        return self

    def euler(self):
        """Of its whole surface: 2 for each piece of it, less 2 for each hole through it"""
        points = {end for edge in self.edges for end in edge.ends}
        return len(points) - len(self.edges) + sum(2 - sum(loop[0] != "vertex" for loop in face.loops) if face.euler is None else face.euler
                                                   for face in self.faces)


def moved(shape, turn=((1, 0, 0), (0, 1, 0), (0, 0, 1)), by=(0, 0, 0), size=1.0):
    """Turned, made larger, and then moved. The columns of `turn` are where the axes go."""
    turn, by = np.array(turn, float), np.array(by, float)
    point = lambda p: tuple(float(x) for x in size * (turn @ np.array(p, float)) + by)
    way = lambda d: tuple(float(x) for x in turn @ np.array(d, float))

    def curve(own):
        kind, *rest = own
        if kind == "line":
            return own
        if kind == "spline":
            degree, points, knots, weights = rest
            return (kind, degree, [point(p) for p in points], knots, weights)
        if kind == "trimmed":
            return (kind, curve(rest[0]), *rest[1:])
        if kind == "ray":
            return (kind, point(rest[0]), way(rest[1]))
        centre, axis, x, *radii = rest
        return (kind, point(centre), way(axis), way(x), *(size * r for r in radii))

    def surface(own):
        kind, *rest = own
        if kind == "spline":
            degrees, net, knots, weights = rest
            return (kind, degrees, [[point(p) for p in row] for row in net], knots, weights)
        if kind == "swept":
            return (kind, curve(rest[0]), tuple(size * d for d in way(rest[1])))
        if kind == "turned":
            return (kind, curve(rest[0]), point(rest[1]), way(rest[2]))
        origin, axis, x, *sizes = rest
        if kind == "cone":
            return (kind, point(origin), way(axis), way(x), size * sizes[0], sizes[1])
        return (kind, point(origin), way(axis), way(x), *(size * r for r in sizes))
    return replace(
        shape, points=[point(p) for p in shape.points], edges=[Edge(edge.ends, curve(edge.curve)) for edge in shape.edges],
        faces=[replace(face, surface=surface(face.surface)) for face in shape.faces],
        volume=None if shape.volume is None else shape.volume * size ** 3, area=None if shape.area is None else shape.area * size ** 2)


def rotation(axis, angle):
    """The columns say where the axes go."""
    x, y, z = unit(axis)
    c, s = math.cos(angle), math.sin(angle)
    d = 1 - c
    return ((c + x * x * d, x * y * d - z * s, x * z * d + y * s), (y * x * d + z * s, c + y * y * d, y * z * d - x * s),
            (z * x * d - y * s, z * y * d + x * s, c + z * z * d))


@dataclass
class Style:
    """What a file may say in several ways"""
    unit: str = "mm"
    degrees: bool = False
    uncertainty: float = 1e-6
    schema: str = "AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }"
    # Of each loop's bound and face: FACE_OUTER_BOUND or only FACE_BOUND
    outer: bool = True
    # Cavities as in ISO 10303-42, or with the faces of their shells turned
    comments: bool = False
    product: str = ""


UNITS = {
    "m": ("$", 1.0, None), "cm": (".CENTI.", 1.0, None), "mm": (".MILLI.", 1.0, None), "um": (".MICRO.", 1.0, None), "km": (".KILO.", 1.0, None),
    "in": (".MILLI.", 25.4, "INCH"), "ft": (".MILLI.", 304.8, "FOOT"),
}
METRES = {"m": 1.0, "cm": 1e-2, "mm": 1e-3, "um": 1e-6, "km": 1e3, "in": 0.0254, "ft": 0.3048}


def number(value):
    """With all its digits, but without the last bits that rounding left"""
    text = f"{float(value):.15g}".upper()
    if "E" in text:
        digits, power = text.split("E")
        return f"{digits if '.' in digits else digits + '.'}E{int(power)}"
    return text if "." in text or "N" in text else text + "."


class File:
    def __init__(self, style=Style()):
        self.style = style
        self.entities = []
        self.known = {}

    def add(self, text):
        """An entity that says the same as an earlier one is that one, as long as it has no identity of its own."""
        if text.startswith(("CARTESIAN_POINT", "DIRECTION", "AXIS2", "AXIS1", "VECTOR")):
            if text in self.known:
                return self.known[text]
            self.known[text] = len(self.entities) + 1
        self.entities.append(text)
        return len(self.entities)

    def refs(self, numbers):
        return "(" + ",".join(f"#{number}" for number in numbers) + ")"

    def point(self, at):
        # A coordinate that is only rounding is none.
        size = max(map(abs, at), default=0.0)
        return self.add("CARTESIAN_POINT('',({}))".format(",".join(number(0.0 if abs(x) < 1e-15 * size else x) for x in at)))

    def way(self, way):
        return self.add("DIRECTION('',({}))".format(",".join(number(0.0 if abs(x) < 1e-16 else x) for x in way)))

    def vector(self, way, size):
        return self.add(f"VECTOR('',#{self.way(way)},{number(size)})")

    def axes(self, origin, z, x):
        return self.add(f"AXIS2_PLACEMENT_3D('',#{self.point(origin)},#{self.way(z)},#{self.way(x)})")

    def angle(self, radians):
        return number(math.degrees(radians) if self.style.degrees else radians)

    def curve(self, curve, ends=None):
        kind, *rest = curve
        if kind == "line":
            a, b = ends
            way = add(b, a, -1.0)
            size = math.sqrt(dot(way, way))
            way = tuple(x / size for x in way) if size > 0 else X
            return self.add(f"LINE('',#{self.point(a)},#{self.vector(way, 1.0)})")
        if kind == "ray":
            return self.add(f"LINE('',#{self.point(rest[0])},#{self.vector(rest[1], 1.0)})")
        if kind == "trimmed":
            basis, *ends = rest
            low, high = (f"(PARAMETER_VALUE({self.angle(end)}))" for end in ends)
            return self.add(f"TRIMMED_CURVE('',#{self.curve(basis)},{low},{high},.T.,.PARAMETER.)")
        if kind == "spline":
            degree, points, knots, weights = rest
            names, counts = grouped(knots)
            closed = ".T." if math.dist(points[0], points[-1]) < 1e-12 else ".F."
            points = self.refs([self.point(p) for p in points])
            if weights is None:
                return self.add(f"B_SPLINE_CURVE_WITH_KNOTS('',{degree},{points},.UNSPECIFIED.,{closed},.F.,{counts},{names},.UNSPECIFIED.)")
            return self.add(f"(BOUNDED_CURVE() B_SPLINE_CURVE({degree},{points},.UNSPECIFIED.,{closed},.F.) B_SPLINE_CURVE_WITH_KNOTS({counts},{names},"
                            f".UNSPECIFIED.) CURVE() GEOMETRIC_REPRESENTATION_ITEM() RATIONAL_B_SPLINE_CURVE(({','.join(map(number, weights))})) "
                            "REPRESENTATION_ITEM(''))")
        centre, axis, x, *radii = rest
        return self.add(f"{kind.upper()}('',#{self.axes(centre, axis, x)},{','.join(map(number, radii))})")

    def surface(self, surface):
        kind, *rest = surface
        if kind == "spline":
            degrees, net, knots, weights = rest
            (u, us), (v, vs) = map(grouped, knots)
            rows = "(" + ",".join(self.refs([self.point(p) for p in row]) for row in net) + ")"
            is_closed = [".T." if all(math.dist(a, b) < 1e-12 for a, b in pairs) else ".F."
                         for pairs in (list(zip(net[0], net[-1])), [(row[0], row[-1]) for row in net])]
            common = f"{degrees[0]},{degrees[1]},{rows},.UNSPECIFIED.,{is_closed[0]},{is_closed[1]},.F."
            own = f"{us},{vs},{u},{v},.UNSPECIFIED."
            if weights is None:
                return self.add(f"B_SPLINE_SURFACE_WITH_KNOTS('',{common},{own})")
            weights = "(" + ",".join("(" + ",".join(map(number, row)) + ")" for row in weights) + ")"
            return self.add(f"(BOUNDED_SURFACE() B_SPLINE_SURFACE({common}) B_SPLINE_SURFACE_WITH_KNOTS({own}) GEOMETRIC_REPRESENTATION_ITEM() "
                            f"RATIONAL_B_SPLINE_SURFACE({weights}) REPRESENTATION_ITEM('') SURFACE())")
        if kind == "swept":
            curve, by = rest
            size = math.sqrt(dot(by, by))
            return self.add(f"SURFACE_OF_LINEAR_EXTRUSION('',#{self.curve(curve)},#{self.vector(unit(by), size)})")
        if kind == "turned":
            curve, origin, axis = rest
            axis = self.add(f"AXIS1_PLACEMENT('',#{self.point(origin)},#{self.way(axis)})")
            return self.add(f"SURFACE_OF_REVOLUTION('',#{self.curve(curve)},#{axis})")
        origin, axis, x, *sizes = rest
        axes = self.axes(origin, axis, x)
        name = {"plane": "PLANE", "cylinder": "CYLINDRICAL_SURFACE", "cone": "CONICAL_SURFACE", "sphere": "SPHERICAL_SURFACE", "torus": "TOROIDAL_SURFACE"}[kind]
        words = [number(sizes[0]), self.angle(sizes[1])] if kind == "cone" else list(map(number, sizes))
        return self.add(f"{name}('',{','.join([f'#{axes}', *words])})")

    def shape(self, shape):
        """Its solid, or its sheet"""
        vertices = [self.add(f"VERTEX_POINT('',#{self.point(point)})") for point in shape.points]
        edges = []
        for edge in shape.edges:
            curve = self.curve(edge.curve, [shape.points[end] for end in edge.ends])
            a, b = (vertices[end] for end in edge.ends)
            edges.append(self.add(f"EDGE_CURVE('',#{a},#{b},#{curve},.T.)"))
        faces = []
        for face in shape.faces:
            bounds = []
            for loop in face.loops:
                if loop[0] == "vertex":
                    ring = self.add(f"VERTEX_LOOP('',#{vertices[loop[1]]})")
                else:
                    steps = [self.add(f"ORIENTED_EDGE('',*,*,#{edges[edge]},{'.T.' if along else '.F.'})") for edge, along in loop]
                    ring = self.add(f"EDGE_LOOP('',{self.refs(steps)})")
                kind = "FACE_OUTER_BOUND" if self.style.outer and not bounds else "FACE_BOUND"
                bounds.append(self.add(f"{kind}('',#{ring},.T.)"))
            surface = self.surface(face.surface)
            faces.append(self.add(f"ADVANCED_FACE('{face.name}',{self.refs(bounds)},#{surface},{'.T.' if face.same else '.F.'})"))
        if shape.kind == "sheet":
            shells = [self.add(f"OPEN_SHELL('',{self.refs([faces[face] for face in shell])})") for shell in shape.shells]
            return self.add(f"SHELL_BASED_SURFACE_MODEL('{shape.name}',{self.refs(shells)})")
        outer, *voids = [self.add(f"CLOSED_SHELL('',{self.refs([faces[face] for face in shell])})") for shell in shape.shells]
        if not voids:
            return self.add(f"MANIFOLD_SOLID_BREP('{shape.name}',#{outer})")
        voids = [self.add(f"ORIENTED_CLOSED_SHELL('',*,#{shell},.T.)") for shell in voids]
        return self.add(f"BREP_WITH_VOIDS('{shape.name}',#{outer},{self.refs(voids)})")

    def context(self):
        prefix, factor, name = UNITS[self.style.unit]
        length = self.add(f"(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT({prefix},.METRE.))")
        if name:
            factor = self.add(f"LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE({number(factor)}),#{length})")
            length = self.add(f"(CONVERSION_BASED_UNIT('{name}',#{factor}) LENGTH_UNIT() NAMED_UNIT(*))")
        angle = self.add("(NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.))")
        if self.style.degrees:
            factor = self.add(f"PLANE_ANGLE_MEASURE_WITH_UNIT(PLANE_ANGLE_MEASURE({number(math.pi / 180)}),#{angle})")
            angle = self.add(f"(CONVERSION_BASED_UNIT('DEGREE',#{factor}) NAMED_UNIT(*) PLANE_ANGLE_UNIT())")
        solid = self.add("(NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT())")
        uncertainty = self.add(f"UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE({number(self.style.uncertainty)}),#{length},'distance_accuracy_value','')")
        return self.add(f"(GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{uncertainty})) "
                        f"GLOBAL_UNIT_ASSIGNED_CONTEXT((#{length},#{angle},#{solid})) REPRESENTATION_CONTEXT('',''))")

    def product(self, name):
        """A product with its definition, and what ties a shape to it"""
        if "application" not in self.known:
            context = self.add("APPLICATION_CONTEXT('mechanical design')")
            self.known["application"] = self.add(f"PRODUCT_CONTEXT('',#{context},'mechanical')")
            self.known["design"] = self.add(f"PRODUCT_DEFINITION_CONTEXT('part definition',#{context},'design')")
        product = self.add(f"PRODUCT('{name}','{name}','',(#{self.known['application']}))")
        version = self.add(f"PRODUCT_DEFINITION_FORMATION('','',#{product})")
        definition = self.add(f"PRODUCT_DEFINITION('design','',#{version},#{self.known['design']})")
        return definition, self.add(f"PRODUCT_DEFINITION_SHAPE('','',#{definition})")

    def text(self, name):
        lines = ["ISO-10303-21;", "HEADER;", "FILE_DESCRIPTION(('A made shape of the meshR corpus'),'2;1');",
                 f"FILE_NAME('{name}','',(''),(''),'tests/corpus/make.py','','');", f"FILE_SCHEMA(('{self.style.schema}'));", "ENDSEC;", "DATA;"]
        for place, entity in enumerate(self.entities):
            lines.append(f"#{place + 1}={entity};")
            if self.style.comments and place % 7 == 0:
                lines.append(f"/* {place}: a comment with a ' in it; and #1=NOTHING(); */")
        return "\n".join(lines + ["ENDSEC;", "END-ISO-10303-21;", ""])


def grouped(knots):
    """Each knot once, and how often"""
    names, counts = [], []
    for knot in knots:
        if names and knot == names[-1]:
            counts[-1] += 1
        else:
            names.append(knot)
            counts.append(1)
    return "(" + ",".join(map(number, names)) + ")", "(" + ",".join(map(str, counts)) + ")"


def written(shapes, name, style=Style()):
    """A file with all shapes in one representation"""
    file = File(style)
    items = [file.shape(shape) for shape in shapes]
    context = file.context()
    items.append(file.axes((0, 0, 0), Z, X))
    _, tie = file.product(style.product or name)
    kind = "ADVANCED_BREP_SHAPE_REPRESENTATION" if all(shape.kind == "solid" for shape in shapes) else "MANIFOLD_SURFACE_SHAPE_REPRESENTATION"
    representation = file.add(f"{kind}('',{file.refs(items)},#{context})")
    file.add(f"SHAPE_DEFINITION_REPRESENTATION(#{tie},#{representation})")
    return file.text(name)


def assembled(parts, name, style=Style()):
    """An assembly: a list of (shape, [(turn, by), ...]), each a part of its own that stands in several places"""
    file = File(style)
    context = file.context()
    top, top_tie = file.product(name)
    home = file.axes((0, 0, 0), Z, X)
    uses, ends = [], [home]
    for number_of_part, (shape, places) in enumerate(parts):
        solid = file.shape(shape)
        definition, tie = file.product(f"{shape.name} {number_of_part}")
        own = file.add(f"ADVANCED_BREP_SHAPE_REPRESENTATION('',(#{solid},#{home}),#{context})")
        file.add(f"SHAPE_DEFINITION_REPRESENTATION(#{tie},#{own})")
        for turn, by in places:
            columns = list(zip(*turn))
            there = file.axes(by, columns[2], columns[0])
            ends.append(there)
            uses.append((definition, own, there))
    whole = file.add(f"SHAPE_REPRESENTATION('',{file.refs(ends)},#{context})")
    file.add(f"SHAPE_DEFINITION_REPRESENTATION(#{top_tie},#{whole})")
    for count, (definition, own, there) in enumerate(uses):
        usage = file.add(f"NEXT_ASSEMBLY_USAGE_OCCURRENCE('{count}','use {count}','',#{top},#{definition},$)")
        tie = file.add(f"PRODUCT_DEFINITION_SHAPE('','',#{usage})")
        change = file.add(f"ITEM_DEFINED_TRANSFORMATION('','',#{home},#{there})")
        relation = file.add(f"(REPRESENTATION_RELATIONSHIP('','',#{own},#{whole}) REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#{change}) "
                            "SHAPE_REPRESENTATION_RELATIONSHIP())")
        file.add(f"CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#{relation},#{tie})")
    return file.text(name)
