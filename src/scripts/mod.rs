
use rustez::prelude::*;

mod door_interaction;

pub fn register(app: RustEZ) -> RustEZ {
    app
        .script::<door_interaction::DoorInteraction>("DoorInteraction")
}
