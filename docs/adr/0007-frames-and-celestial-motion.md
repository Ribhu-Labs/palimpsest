# Nested frames, and bodies that move by a formula of game time

`VISION.md` puts bodies on rails and the player under a sky that follows from them. So the
core works out where a body is, and how it is turned, from the game time alone, and moves
positions between a system, a body and the surface of a region.

The research team made decisions D1 to D6 on 2026-12-22 under AGENTS.md rule 12 (#28). The
points marked "implementer" were left open there and settled while building it. "Run" and
"read" mean what they mean in [ADR 0002](0002-rust-workspace-determinism-and-ci-installs.md).

This is a draft: it has D1 and D3, as far as the code has them. The fields of a pack, the
queries and the acceptance test follow.

## Decisions

- **D1. Three frames,** in metres and `f64`, each nested in the one before
  (`crates/core/src/frame.rs`). The *system frame* starts at the system's root body and does
  not turn. A *body frame* starts at the centre of a body and turns with it; it is the one
  that a stored position is in (ADR 0006). A *surface frame* starts at the centre of a region
  on the reference sphere, with the axes east, north and up. `Frame::to_parent` and
  `Frame::to_child` move a position. Implementer:
  - The parent of every body frame is the system frame, also for a moon.
  - The pole is the third axis of a body, as for the faces of
    [ADR 0003](0003-path-ids-generators-and-world-scale.md), D6. `axial_tilt` is the angle
    between it and the third axis of the system frame, and not the plane of the orbit. It
    leans away from the second axis, because no field says which way, and stays so.
  - A body turns towards the east. A tilt of more than a quarter turn makes it turn the other
    way as seen from the system's north. When the game starts, its first axis is the system's,
    whatever the tilt.
  - At a pole nothing is east. The second axis of the body stands in for it. This is the
    middle region of the faces 4 and 5 of a grid with an odd number of regions along a side.
  - A frame can only be made from finite values, a period and a radius above 0, and a region
    that the grid has. Else there is none (`None`).
  - **What a round trip keeps.** To the parent and back is within 1e-6 m between a region and
    its body (run: a property test, for radii from 1 km to a million km). Between a body and
    its system it is that up to 4.5e9 m from the root, and beyond, the distance times 2^-52:
    2.2e-5 m at 1e11 m (run: a property test, up to 1e13 m on each axis). No code can do better
    with a position in one `f64` for each axis: at 1e11 m, neighbouring numbers are 1.5e-5
    apart.
- **D3. Motion** (`crates/core/src/celestial.rs`). The period comes from Kepler's third law,
  the mean anomaly from the time, the eccentric anomaly from Newton's method, and the position
  from that. Nothing is kept between calls, and no call steps through time. Implementer:
  - The epoch is the start of the game, time 0. Game time has no earlier value.
  - An orbit gives a position from the centre of the parent, along the axes of the system
    frame, which do not turn with the parent. So the position of a moon in the system is a sum.
  - **40 steps of Newton's method, always.** They start at the mean anomaly plus the
    eccentricity, or at pi if that is less, from where they come nearer from one side only.
    How many are needed (run, 55,998 mean anomalies from 0 to 2 pi for each eccentricity,
    against halving; the error is that of the position, as a part of the semi-major axis):

    | Eccentricity | Steps for 1e-9 | Error after 40 |
    | --- | --- | --- |
    | 0.1 | 4 | 9.9e-16 |
    | 0.5 | 5 | 1.5e-15 |
    | 0.9 | 7 | 3.7e-15 |
    | 0.99 | 10 | 1.2e-14 |
    | 0.999999 | 20 | 1.3e-12 |
    | the last number below 1 | 27 | 6.4e-11 |

    So every eccentricity from 0 up to 1 will do, and none needs a limit of its own.
    `OnOrbit::iterations` is the number of steps that a call took.
  - **Values that give no orbit give no position** (`None`): an eccentricity outside 0 to 1,
    1 itself included, an angle that is not finite, and an axis or a `gm` that is not finite,
    not above 0, or gives a period that no `f64` holds. Any finite angle will do, however
    large, and so will any game time.
  - **Far from the epoch** the rounding of the period adds up over the revolutions. After
    5,000 to 10,000 years of 366 standard days, a body with a period of 3 to 10 days was at
    most 2.2e-9 radians from where arithmetic with 60 digits has it, and one with 100 to 400
    days at most 6.0e-11 (run, the formula in Python, 20,000 orbits each).
