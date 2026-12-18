//! Which way up the board is lying, from the accelerometer's Z axis.
//!
//! Flat and face-up, gravity reads about +1 g on Z; face-down, about -1 g.
//! A reading only counts once it has held steady for a moment, so picking
//! the board up or bumping the desk doesn't flip it by accident.

use embassy_time::{Duration, Instant};

/// Past this much of 1 g, the board is clearly lying on one side
const THRESHOLD_G: f32 = 0.7;

/// How long a new side must hold before it counts
const SETTLE: Duration = Duration::from_millis(600);

#[derive(Clone, Copy, PartialEq, Eq, defmt::Format)]
pub enum Face {
    Up,
    Down,
}

pub struct FaceDetector {
    face: Face,
    /// A different side seen recently, and when it was first seen
    candidate: Option<(Face, Instant)>,
}

impl FaceDetector {
    pub const fn new() -> Self {
        Self {
            face: Face::Up,
            candidate: None,
        }
    }

    pub fn face(&self) -> Face {
        self.face
    }

    /// Feed in a Z reading in g. Returns the new side when it changes.
    pub fn update(&mut self, z: f32, now: Instant) -> Option<Face> {
        let seen = if z > THRESHOLD_G {
            Face::Up
        } else if z < -THRESHOLD_G {
            Face::Down
        } else {
            // On its edge or in the hand: keep whatever it was. Holding the
            // board tilted to peek doesn't count as turning it over.
            self.candidate = None;
            return None;
        };

        if seen == self.face {
            self.candidate = None;
            return None;
        }

        match self.candidate {
            Some((face, since)) if face == seen => {
                if now - since >= SETTLE {
                    self.face = seen;
                    self.candidate = None;
                    return Some(seen);
                }
            }
            _ => self.candidate = Some((seen, now)),
        }
        None
    }
}
