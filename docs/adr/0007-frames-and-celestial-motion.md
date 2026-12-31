# Nested frames, and bodies that move by a formula of game time

`VISION.md` puts bodies on rails and the player under a sky that follows from them. So the
core works out where a body is, and how it is turned, from the game time alone, and moves
positions between a system, a body and the surface of a region.

The research team made decisions D1 to D6 on 2026-12-22 under AGENTS.md rule 12 (#28), and D7
to D23 on 2026-12-23, in four comments there and a correction of the third. This records each
of them that still says how the core works or how it is checked. The points marked
"implementer" were left open there and settled while building it. D15 let those in D1 and D3
stand, and D19 those in D4, D9 and D10. D22 is the last point of D4, and D23 amends D15. "Run"
and "read" mean what they mean in
[ADR 0002](0002-rust-workspace-determinism-and-ci-installs.md). On 2026-12-24 #156 made D1 and
D10 say where the ranges of a radius, a period and a `gm` begin. On 2026-12-24 #162 added
`radius` and the reason for the range of `gm` to D10, and made D3 exact on the period.

## Decisions

- **D1. Three frames,** in metres and `f64`, each nested in the one before
  (`crates/core/src/frame.rs`). The *system frame* starts at the system's root body and does
  not turn. A *body frame* starts at the centre of a body and turns with it; it is the one
  that a stored position is in (ADR 0006). A *surface frame* starts at the centre of a region
  on the reference sphere, with the axes east, north and up. `Frame::to_parent` and
  `Frame::to_child` move a position. Implementer:
  - The parent of every body frame is the system frame, also for a moon. So the parent of a
    frame is not the `parent` of a record, which is the body that it goes round (D10).
  - The pole is the third axis of a body, as for the faces of
    [ADR 0003](0003-path-ids-generators-and-world-scale.md), D6. `axial_tilt` is the angle
    between it and the third axis of the system frame, and not the angle to the plane of
    the orbit: that follows from the tilt and the orbit together. The pole leans away from the
    second axis and stays so, for every body the same way, because no field says which way.
  - A body turns towards the east. A tilt of more than a quarter turn makes it turn the other
    way as seen from the system's north. When the game starts, its first axis is the system's,
    whatever the tilt.
  - At a pole nothing is east. The second axis of the body stands in for it. This is the
    middle region of the faces 4 and 5 of a grid with an odd number of regions along a side.
  - A frame can only be made from finite values, a period and a radius that are normal numbers
    above 0, and a region that the grid has. Else there is none (`None`).
- **D2. The fields of the motion of a `body`** are optional, and in metres, seconds and
  radians. The names are in [ADR 0004](0004-content-pack-format.md) and the ranges under D10.
  - `gm`: the gravitational parameter, in m^3/s^2.
  - `rotation_period`: the time of one turn against the stars. `axial_tilt`: see D1.
  - `orbit.semi_major_axis` and `orbit.eccentricity`: the size and the shape of the ellipse.
  - `orbit.inclination`: the angle between the plane of the orbit and that of the first two
    axes of the system frame. For a moon too it is not from the equator of its planet.
  - `orbit.ascending_node`: from the first axis to where the body crosses that plane towards
    the third axis. `orbit.argument_of_periapsis`: from there to the nearest point, in the
    direction of the motion. `orbit.mean_anomaly_at_epoch`: the mean anomaly at game start.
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

    So every eccentricity from 0 to below 1 loads (D16).
    `OnOrbit::iterations` is the number of steps that a call took.
  - **Values that give no orbit give no position** (`None`): an eccentricity outside 0 to 1,
    1 itself included, an angle that is not finite, an axis or a `gm` that is not finite or not
    above 0, an axis that divided by the `gm` is too large or too small for an `f64`, and an
    axis and a `gm` whose period is not a normal number above 0. The period is worked out as
    `a sqrt(a / gm) 2 pi`, so an orbit can have none although an `f64` could hold it. Any finite
    angle will do, however large, and so will any game time.
- **D4. Queries** (`crates/core/src/sky.rs`): `position` in the system frame, `orientation`,
  and `sky`. They are functions of a setting and a game time (D12), so `Core` has no new method,
  and no command, fact, event or save uses them. `sky` gives for each other body of the system,
  in the order of the IDs, the direction along east, north and up of the player's region, and
  the angular radius. Day, night, seasons and eclipses follow from it and have no code.
  Implementer:
  - The three axes are those at the centre of the player's region, wherever in it the player is.
    A ship can be at a body without regions, and there they are those at its own place
    ([ADR 0020](0020-ships-flight-and-the-drive.md), D27).
    So the third coordinate is the height over the horizon there. The angle between the two
    places, as seen from the centre of the body, is the most that the player's own horizon
    differs: at most about 8e-4 radians in a region of the demo's planet, and 3e-3 on its moon
    (arithmetic, not a run).
  - The ground hides nothing: a body below the horizon of the region's centre has a direction
    below it.
  - The player inside a body, nearer to its centre than its radius, sees it all round: the
    angular radius is pi. On its surface that is half as much, and at its very centre the
    direction is `[0, 0, 0]`, the only one that is not a unit vector.
  - A place in the sky query is not the centre of its body, and no coordinate is more than
    1e18 m from it. Beyond that a square can be too large for a number.
  - The way to a body is taken in the frame of the player's body and then turned onto the axes of
    the region. So the radius of the player's body has no part in it: with a radius of 1e300 m,
    which a pack can give, the way would be lost in the distance to the ground.
- **D5. Tolerances:** see D9.
- **D7 and D8. The demo** has a fourth body, "Outer planet", so that two go round its star. It
  has no `region_grid`, so nobody can go there on foot. `generators::Body` stays a radius and a
  grid:
  no generator reads the new fields, so no version changes.
- **D9. How A7 is tested** (`crates/core/tests/acceptance/a7_celestial_bodies.rs`). What is
  expected comes from the fields of the records by formulas of the test's own: `a` the
  semi-major axis, `e` the eccentricity, `T` the period, `n` = 2 pi / `T`. The times go to
  10,000 game years of 365.25 standard days, 3,652,500 days in all. A body is measured from its
  parent at the same time.
  - The distances to the two foci add up to `2a`, and the body is in its plane, each to 1e-9 of
    `a`.
  - The mean anomaly, worked back from the position, is right to 1e-9 + 8 x 2^-52 x `n t`
    radians. The second term is what rounding makes of the angle gone through since time 0.
  - One period later, rounded to whole time units, the body is where it was, but for that
    allowance and for how far it goes in the time that was rounded off.
  - The square of the ratio of the two periods around the star is the cube of that of the axes, to
    3e-9 (implementer). The test gets each period from how far the body goes in 0.45 of it, which
    is more than 2.8 radians. The allowance for the mean anomaly at both ends of that is 2e-9
    radians, so a period is right to 7.1e-10 of itself. That counts twice in the square, for two
    bodies: 2.83e-9.
  - Small steps of gravity bring it to the same place to 1e-6 of `a`, over three orbits.
  - 1e-9 of each demo axis is at least ten times what two neighbouring numbers are apart at the
    distance of the parent, so measuring from the parent hides no error.

  Found in the demo (run), as a part of what is allowed: the shape 1.4e-4, the plane 1.3e-5, the
  time 0.11 (4.7e-10 radians), a period later 0.90, the small steps 5.7e-7. The largest is the
  moon each time but the last. The 0.90 is no near miss: it is the way that the moon really goes
  in the time that was rounded off, which the allowance bounds from above. Worked out to 60
  digits for the same 1,405 times, that way comes to the same 0.9014 at the largest (run).
- **D10. What loads.** What the records of a pack show to be wrong is refused at load, with its
  place.

  | Field | Loads |
  | --- | --- |
  | `radius`, `gm` | a finite float above 0 and not below the smallest normal `f64`, about 2.2e-308 |
  | `rotation_period` | from 1.0e-3 to 1.0e18 |
  | `axial_tilt`, `orbit.inclination` | from 0 to pi |
  | `orbit.semi_major_axis` | from 1.0 to 1.0e18 |
  | `orbit.eccentricity` | from 0 to below 1 (D16) |
  | the other three angles | any finite float |

  - The terrain asks for more of the `radius` of a body with a `region_grid`
    ([ADR 0003](0003-path-ids-generators-and-world-scale.md), Ranges of the terrain parameters).
  - Where the range of `gm` begins is a choice (#156): only the loader asks for a normal `gm`,
    and D15 says what a very small one does to an orbit. No body that anyone would make has a
    smaller one, the property test of the next point takes `gm` from there up, and `radius`,
    `gm` and the `footprint` of a building then have one range and one wording of it. A smaller
    `radius` is refused by the frames (D1) and by the terrain.
  - Within the outer bounds no game time makes a number that is not finite (run: a property
    test over these ranges, with any time, which takes no `radius` below 1e4 m).
  - The fields of `orbit` come together, with a `parent` that has a `gm`. The two fields of the
    rotation come together. Each one that lacks is a problem on that field, after the merge. A
    body with none of them loads.
  - The bodies of a system form trees. No body is its own parent, no parents form a cycle, a
    parent is directly under the same system, and a body is at most 8 steps of `parent` from
    one without a parent (`MOST_PARENTS` in `crates/core/src/setting.rs`). A system may have
    several bodies without a parent.
    - D20: a cycle of up to 9 bodies is reported once, on the body of it whose ID comes first,
      with the IDs of its bodies. In a longer one each body has more than 8 steps, and reports
      that, without the IDs. The walk stops at the limit, which bounds the work and the message
      for a pack from anyone.
    - Implementer: a body whose parent is in another system reports it. The bodies that orbit
      that body do not report it again: their own parent is where it should be.
  - A query gives an error that names the body and the field, or the system, and never a guess:
    where a `parent` has no orbit with it, where there is no rotation, where more than one body of
    the system has no parent, so that nothing says where the system starts, and for `sky` also
    where the player's body has no `region_grid`, but not for a ship in a game (ADR 0020, D27).
- **D13. What a round trip keeps.** To the parent and back is within 1e-6 m between a region
  and its body (run: a property test, for radii from 1 km to a million km). Between a body and
  its system it is within the larger of 1e-6 m and 2^-52 times the distance of the body from
  the origin plus that of the position from the body (run: a property test, up to 1e13 m on
  each axis): 2.2e-5 m at 1e11 m. The test compares with the position that it put in. No code
  can do better with one `f64` for each axis: at 1e11 m, neighbouring numbers are 1.5e-5 m
  apart, and a bound of 1e-6 m failed at 4.65e10 m on an addition alone (run).
  - So **nothing that is stored, or shown near the player, goes through the system frame and
    back.** It is worked out in the frame of the body or of the surface. The system frame says
    where the bodies are, and there 1e-5 m is nothing.
- **D14. Far from the epoch** the rounding of the period adds up over the revolutions, and D9
  allows for that. After 5,000 to 10,000 years of 366 standard days, a body with a period of 3
  to 10 days was at most 2.2e-9 radians from where arithmetic with 60 digits has it, and one with
  100 to 400 days at most 6.0e-11 (run, the formula in Python, 20,000 orbits each). D9 allows
  3.0e-9 to 1.5e-8 radians for the first.
- **D15, amended by D23. Who refuses what has no answer.** The functions of D1 and D3 know no
  body, so they give `None`. The loader calls those of D3 for each body that has the fields.
  Within the ranges of D10 one thing is refused so, as a problem on `orbit.semi_major_axis`: an
  axis that divided by the `gm` of its parent is more than the largest `f64`, about 1.8e308. An
  axis of 1e18 m with a `gm` of 1e-291 is one, though its period would be 2.0e173 s. No body
  that anyone would make has so small a `gm`, and to work the period out another way would
  change the last bits of other periods. Whether there is an answer does not depend on the time.
  So in a setting that loads, a query fails only for the reasons in D10, or for a body or a
  place that is not there.
- **D16. Every eccentricity from 0 to below 1.** D10 first stopped at 0.9, because no fixed
  number of steps would do as it goes to 1. In `f64` there is a last number below 1, and 27
  steps are enough there (the table in D3). Near 1 a place is still only known as well as its
  time: near the parent a body moves sqrt((1 + e) / (1 - e)) times as fast as on a circle.

Each realm of the demo has one constant for its places, axes and sky, the same on both platforms, in
`crates/core/tests/determinism.rs`. D6, D11, D17, D18 and D21 are about the Issue, the order of
the work and the other documents.

## Consequences

- The client can place the bodies and light the ground from `sky` alone. It computes no orbit.
  It draws the ground and the sky along the same axes, those at the centre of the player's
  region.
- An error of `sky` is a state for the client to show, and not a fault. A teleport takes any
  finite place, so it can put the player beyond the 1e18 m of D4, and a setting whose bodies have
  no motion has no sky.
- A change to where a demo body is, how it is turned or what the sky there shows changes the
  constant of its realm in `determinism.rs`.
- A later field for the direction of the lean, or for the turn at the epoch, has today's
  direction and 0 as its default, and no pack that loads changes.
- `sky` reads every body of the setting and works out each chain of parents again. A system
  with thousands of bodies, asked on every frame, would need the places kept for one time.
- Precession and the pull of bodies on each other are not there (`VISION.md`).

## Not verified

- By reading, every rotation in range has axes. So no test sees the loader refuse one that has
  none, or a query fail because of an orbit or a rotation that the loader took.
- The solver was compared with halving, and D14 with a copy of the formula in Python, on
  aarch64 only.
