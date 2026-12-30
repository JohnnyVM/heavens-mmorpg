use crate::geometry::wall_hit;
use crate::{Motion, ReturnStroke, Scalar, Time, Vector, WeaponMotion, WeaponPose};
use std::array;

/// The outward stroke ends at `turnaround`. An empty wall list means
/// the weapon completed its outward arc without striking terrain.
pub struct WallResponse {
    pub turnaround: Time,
    pub walls: Vec<usize>,
    pub returning: ResolvedReturn,
}

/// Piecewise motion over the return's own interval [0, 1].
pub struct ResolvedReturn {
    segments: Vec<Segment>,
    /// False if further rotation would penetrate terrain even after clipping.
    pub completed: bool,
}

/// Final pivot and every obstacle first touched while sliding a box.
pub struct SlideResult {
    pub end: Vector,
    pub contacts: Vec<usize>,
    /// Full requested displacement projected onto the unblocked directions.
    pub tangent: Vector,
}

/// First time a moving box enters another box. Existing face contact that is
/// only sliding or separating does not count as a new collision.
pub fn first_entry(body: &Motion, obstacle: &Motion) -> Result<Option<Time>, &'static str> {
    Ok(wall_hit(body, obstacle, false)?.map(|hit| hit.time))
}

struct Segment {
    start: Scalar,
    end: Scalar,
    motion: WeaponMotion,
}

impl ResolvedReturn {
    /// World-space shoulder and weapon, suitable for arm IK.
    pub fn sample(&self, progress: &Time) -> Result<(Vector, WeaponPose), &'static str> {
        let t = progress.exact_value();
        let segment = self
            .segments
            .iter()
            .find(|s| s.start <= t && t <= s.end)
            .ok_or("return progress outside [0, 1]")?;
        let fraction = &(&t - &segment.start) / &(&segment.end - &segment.start);
        segment.motion.sample_world(&Time::at(fraction))
    }
}

struct Impact {
    time: Time,
    walls: Vec<usize>,
    normals: Vec<Vector>,
}

fn earliest(
    body: &Motion,
    walls: &[Motion],
    outward: bool,
) -> Result<Option<Impact>, &'static str> {
    let mut result: Option<Impact> = None;
    for (index, wall) in walls.iter().enumerate() {
        if !wall.stationary() {
            return Err("terrain must be stationary");
        }
        if !body.may_overlap(wall) {
            continue;
        }
        let Some(hit) = wall_hit(body, wall, outward)? else {
            continue;
        };
        if let Some(first) = &mut result {
            match hit.time.cmp(&first.time) {
                std::cmp::Ordering::Greater => continue,
                std::cmp::Ordering::Equal => {
                    first.walls.push(index);
                    first.normals.extend(hit.normals);
                    continue;
                }
                std::cmp::Ordering::Less => {}
            }
        }
        result = Some(Impact {
            time: hit.time,
            walls: vec![index],
            normals: hit.normals,
        });
    }
    Ok(result)
}

fn dot(a: &Vector, b: &Vector) -> Scalar {
    a.iter()
        .zip(b)
        .fold(0.into(), |sum, (x, y)| &sum + &(x * y))
}

fn remove_projection(v: &mut Vector, axis: &Vector) {
    let factor = &dot(v, axis) / &dot(axis, axis);
    for (component, normal) in v.iter_mut().zip(axis) {
        *component = &*component - &(normal * &factor);
    }
}

// Keep the tangent to the active planes. Each new independent constraint
// removes a dimension, so a corner cannot oscillate between two walls.
fn clip(delta: &mut Vector, normals: Vec<Vector>, blocked: &mut Vec<Vector>) -> bool {
    let mut changed = false;
    for mut normal in normals {
        if !dot(delta, &normal).sign().is_gt() {
            continue;
        }
        for axis in blocked.iter() {
            remove_projection(&mut normal, axis);
        }
        if normal.iter().all(Scalar::is_zero) {
            continue;
        }
        remove_projection(delta, &normal);
        blocked.push(normal);
        changed = true;
    }
    changed
}

impl WeaponMotion {
    /// Stop at the first wall, then reverse once. The shoulder destination
    /// is the requested world position at the end of the return.
    pub fn swing_against_walls(
        &self,
        walls: &[Motion],
        shoulder_end: Vector,
    ) -> Result<WallResponse, &'static str> {
        let hit = earliest(self.body(), walls, true)?;
        let (turnaround, indices, normals) = match hit {
            Some(hit) => (hit.time, hit.walls, hit.normals),
            None => (Time::at(1.into()), Vec::new(), Vec::new()),
        };
        let stroke = self.returning(&turnaround, shoulder_end)?;
        // With a fixed pivot the return visits exactly the already checked
        // outbound poses in reverse, including the first contact.
        let returning = if self.body().fixed_pivot() && stroke.body().fixed_pivot() {
            ResolvedReturn {
                segments: vec![Segment {
                    start: 0.into(),
                    end: 1.into(),
                    motion: stroke.world,
                }],
                completed: true,
            }
        } else {
            stroke.resolve(walls, normals)?
        };
        Ok(WallResponse {
            turnaround,
            walls: indices,
            returning,
        })
    }
}

/// Sweep a translating box against stationary boxes. Stop at each exact
/// entry time, remove the blocked component, and continue along the clear
/// tangent so corners and wall slides share the same contact timeline.
pub fn slide(motion: &Motion, obstacles: &[Motion]) -> Result<SlideResult, &'static str> {
    let mut body = motion.clone();
    let mut contacts = Vec::new();
    let mut blocked = Vec::new();
    let end = Scalar::from(1);
    let start = motion.pose(&0.into()).pivot;
    let destination = motion.pose(&end).pivot;
    let mut tangent = array::from_fn(|i| &destination[i] - &start[i]);
    let mut hold = false;
    loop {
        let Some(hit) = earliest(&body, obstacles, false)? else {
            return Ok(SlideResult {
                end: body.pose(&end).pivot,
                contacts,
                tangent,
            });
        };
        contacts.extend(hit.walls);
        let previous = blocked.len();
        let at = hit.time.exact_value();
        let contact = body.pose(&at).pivot;
        let target = body.pose(&end).pivot;
        let mut delta = array::from_fn(|i| &target[i] - &contact[i]);
        if !clip(&mut delta, hit.normals, &mut blocked) {
            if hold {
                return Err("cannot resolve box contact");
            }
            hold = true;
        }
        body = body.remaining(&at, &delta, hold);
        for axis in &blocked[previous..] {
            remove_projection(&mut tangent, axis);
        }
        if at >= end {
            return Ok(SlideResult {
                end: body.pose(&end).pivot,
                contacts,
                tangent,
            });
        }
    }
}

impl ReturnStroke {
    /// Resolve a return that began for another reason, such as a hit on an actor.
    pub fn resolve_walls(&self, walls: &[Motion]) -> Result<ResolvedReturn, &'static str> {
        self.resolve(walls, Vec::new())
    }

    fn resolve(
        &self,
        walls: &[Motion],
        normals: Vec<Vector>,
    ) -> Result<ResolvedReturn, &'static str> {
        let mut segments = Vec::new();
        let mut blocked = Vec::new();
        let mut start = Scalar::from(0);
        let end = Scalar::from(1);
        let mut body = self.body().clone();
        let mut hold = false;
        let origin = body.pose(&start).pivot;
        let target = body.pose(&end).pivot;
        let mut delta = array::from_fn(|i| &target[i] - &origin[i]);
        if clip(&mut delta, normals, &mut blocked) {
            body = body.remaining(&start, &delta, false);
        }
        loop {
            let Some(hit) = earliest(&body, walls, false)? else {
                segments.push(Segment {
                    start,
                    end,
                    motion: self.with_body(body),
                });
                return Ok(ResolvedReturn {
                    segments,
                    completed: !hold,
                });
            };
            let time = hit.time.exact_value();
            let contact = body.pose(&time).pivot;
            let target = body.pose(&end).pivot;
            let mut delta = array::from_fn(|i| &target[i] - &contact[i]);
            if !clip(&mut delta, hit.normals, &mut blocked) {
                if hold {
                    return Err("cannot resolve terrain contact");
                }
                hold = true;
            }
            let remaining = body.remaining(&time, &delta, hold);
            if !time.is_zero() {
                let next = &start + &(&(&end - &start) * &time);
                segments.push(Segment {
                    start,
                    end: next.clone(),
                    motion: self.with_body(body.prefix(&time)),
                });
                start = next;
            }
            body = remaining;
        }
    }

    fn with_body(&self, body: Motion) -> WeaponMotion {
        WeaponMotion::new(body, self.grip_offset())
    }
}
