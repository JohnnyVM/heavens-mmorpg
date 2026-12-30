//! Continuous contact between moving, rotating solid boxes.
//!
//! The motion parameter runs from 0 to 1 over the caller's chosen duration.
//! Times can be compared without approximation, even for irrational roots.

mod arm;
mod geometry;
mod polynomial;
mod scalar;
pub mod skeleton;
mod time;
mod wall;
mod weapon;

pub use arm::{Arm, ArmPose};
pub use geometry::{
    clear_path, contacts, first_contact, first_contact_from, Contact, Motion, Pose, Quaternion,
    Vector,
};
pub use scalar::Scalar;
pub use time::Time;
pub use wall::{first_entry, slide, ResolvedReturn, SlideResult, WallResponse};
pub use weapon::{ReturnStroke, WeaponMotion, WeaponPose};

/// All box pairs touching at the earliest instant, indexed by input order.
#[derive(Debug, Eq, PartialEq)]
pub struct ContactGroup {
    pub time: Time,
    pub pairs: Vec<(usize, usize)>,
}

pub fn first_contacts(boxes: &[Motion]) -> Option<ContactGroup> {
    let mut result: Option<ContactGroup> = None;
    for (i, a) in boxes.iter().enumerate() {
        for (j, b) in boxes.iter().enumerate().skip(i + 1) {
            let Some(first) = first_contact(a, b) else {
                continue;
            };
            if let Some(group) = &mut result {
                match first.cmp(&group.time) {
                    std::cmp::Ordering::Greater => continue,
                    std::cmp::Ordering::Equal => {
                        group.pairs.push((i, j));
                        continue;
                    }
                    std::cmp::Ordering::Less => {}
                }
            }
            result = Some(ContactGroup {
                time: first,
                pairs: vec![(i, j)],
            });
        }
    }
    result
}
