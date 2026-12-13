// The "DoorInteraction" script. Attach it to actors: Details > + Script > DoorInteraction.
// Press F2 for everything a script can do. Lines starting with // are notes.

// Runs once, when Play starts.
fn begin_play() {
    // `this` is the script's own memory, kept between frames:
    // this.speed = 90.0;
}

// Runs every frame. dt is the seconds since the last frame.
fn tick(dt) {
    // Examples (remove the // to try one):
    // rotate(vec3(0, 90 * dt, 0));          // spin
    // if is_looked_at() {
    //     prompt("Press E");
    //     if action_pressed("Interact") { print("You pressed E on me!"); }
    // }
}

// Something bumped into this actor. other is its id.
fn on_hit(other) {
}
