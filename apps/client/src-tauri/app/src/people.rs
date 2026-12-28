//! The local person of an app handle. `ganbaru-people` owns the identity, the device-local copy of
//! its signing key, the shared profile, and the stored contacts and contact requests.

mod shorthands;

pub(crate) use ganbaru_people::*;
pub(crate) use shorthands::{
    connect_with_identity, ensure_identity, load_identity, local_person, read_profile,
};
