
use rustez::prelude::*;

#[derive(Default)]
pub struct DoorInteraction {
}

#[allow(unused_variables)]
impl Script for DoorInteraction {
    fn begin_play(&mut self, ctx: &mut Ctx) {}

    fn tick(&mut self, ctx: &mut Ctx) {
    }

    fn on_hit(&mut self, ctx: &mut Ctx, other: ActorId) {}
}
