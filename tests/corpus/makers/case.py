"""What a case of the corpus is: a file, what is known of the shape in it, and jobs with what should come of each"""

import math
from dataclasses import dataclass, field

from step import Style, written

CASES = []
# They take a million elements or minutes, and are meshed only as they are drawn, unless --as asks for more.
HEAVY = {"ball_shell_100", "bellows", "cavity_thin", "cone_needle", "foil", "head_ellipsoidal_200", "nozzle_thin_wall", "pinhole", "random_03", "ripples", "rounded_box_fine", "washer_eccentric_2000"}
# Set by each family before its cases
FAMILY = [""]


@dataclass
class Case:
    name: str
    about: str
    text: str
    truth: dict
    runs: list = field(default_factory=list)
    # How hexahedra could fill it: "mapped", "swept", "turned", "blocks", "part" if only a part of it could, or "no"
    hex: str | None = None
    family: str = ""


def family(name):
    FAMILY[0] = name


def add(case):
    case.family = FAMILY[0]
    assert all(case.name != other.name for other in CASES), f"two cases are called {case.name}"
    assert case.runs, f"{case.name} has no job"
    CASES.append(case)
    return case


def meshed(*job, **truth):
    """A job that has to end with a mesh. What is named here is so in place of what the case says."""
    return {"job": list(job), "expect": {"meshed": True}, **({"truth": truth} if truth else {})}


def refused(reasons, *job, why):
    """A job that has to be refused for one of these reasons, and why that is right"""
    return {"job": list(job), "expect": {"refused": reasons.split()}, "why": why}


def either(reasons, *job, why, **truth):
    """A job for which a right mesh and a refusal with one of these reasons are both honest"""
    return {"job": list(job), "expect": {"meshed": True, "refused": reasons.split()}, "why": why, **({"truth": truth} if truth else {})}


def known(shapes, **more):
    """What the runner compares a mesh of solids with"""
    truth = {"volume": math.fsum(shape.volume for shape in shapes), "area": math.fsum(shape.area for shape in shapes), "bodies": len(shapes),
             "pieces": sum(len(shape.shells) for shape in shapes), "euler": sum(shape.euler() for shape in shapes),
             "curved": any(shape.is_curved for shape in shapes)}
    return {**truth, **more}


def tets(sizes=("1/10",), *more, orders=("tet4", "tet10")):
    return [meshed(f"size {size}", f"elements {shape}", *more) for size in sizes for shape in orders]


def many(size, why):
    """Both orders of a shape that takes about as many elements as the limit allows, or more. It is as good to say so as to make them."""
    return [either("too-many-elements", f"size {size}", f"elements {shape}", why=why) for shape in ("tet4", "tet10")]


def solid(name, about, *shapes, sizes=("1/10",), runs=None, style=Style(), hex=None, text=None, **more):
    """A file with solids that has to be meshed with tetrahedra of both orders"""
    text = text or written(shapes, name, style)
    return add(Case(name, about, text, known(shapes, **more), tets(sizes) if runs is None else runs, hex))


def wrong(name, about, text, reasons, *, why, elements=("tet4",), either_way=False, size="1/10", truth=None):
    """A file that can't be meshed, and the reasons that would be right"""
    make = either if either_way else refused
    return add(Case(name, about, text, truth or {}, [make(reasons, f"size {size}", f"elements {shape}", why=why) for shape in elements]))
