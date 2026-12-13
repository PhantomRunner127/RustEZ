
use rustez::prelude::*;

fn main() {
    RustEZ::new("Hello Cube")
        .setup(|world| {
            world.spawn(Actor::cube("Floor").at(0.0, -0.5, 0.0).scaled(20.0, 1.0, 20.0).color(Color::GRAY));
            world.spawn(Actor::sun("Sun"));

            world.spawn(
                Actor::cube("Cube")
                    .at(0.0, 1.5, 0.0)
                    .color(Color::ORANGE)
                    .behavior(Behavior::Rotate { speed: vec3(30.0, 90.0, 0.0) })
                    .behavior(Behavior::Bob { height: 0.4, speed: 2.0 }),
            );

            for i in 0..5 {
                world.spawn(
                    Actor::sphere("Ball")
                        .at(-4.0 + i as f32 * 2.0, 4.0 + i as f32, 3.0)
                        .scaled(0.8, 0.8, 0.8)
                        .color(Color::hex(0x3388FF))
                        .with_physics()
                        .bouncy(0.7),
                );
            }

            world.editor_camera.position = vec3(0.0, 5.0, 12.0);
            world.editor_camera.look_at(vec3(0.0, 1.0, 0.0));
        })
        .run();
}
