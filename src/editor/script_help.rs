
use three_d::egui::{self, Color32, RichText};

enum Item {
    Text(&'static str),
    Api(&'static str, &'static str),
    Code(&'static str),
}

use Item::*;

struct Topic {
    title: &'static str,
    items: &'static [Item],
}

const RHAI_BOOK: &str = "https://rhai.rs/book/";

pub(super) fn open_url(url: &str) {
    #[cfg(windows)]
    let opener = "explorer";
    #[cfg(target_os = "macos")]
    let opener = "open";
    #[cfg(all(unix, not(target_os = "macos")))]
    let opener = "xdg-open";
    let _ = std::process::Command::new(opener).arg(url).spawn();
}

const TOPICS: &[Topic] = &[
    Topic {
        title: "Start here",
        items: &[
            Text("There are two ways to give actors gameplay:"),
            Text("1. Behaviors (no code): select an actor, then Details > + Add Behavior. Spin, bob, move back and forth, player movement, pickups, hazards, goals, jump pads, spawners... See the Behaviors topic."),
            Text("2. Scripts: for anything Behaviors can't do. Select an actor, then Details > + Script > New Script..., give it a name, and write what it does in the Script Editor (File > Script Editor). Press Play and it runs: nothing to compile or install."),
            Text("Scripts are written in Rhai, which looks like Rust. They're saved as Scripts/<Name>.rhai in your data folder and go into exported games automatically."),
            Code(
                r#"// Spin.rhai: spins the actor it's attached to.
fn tick(dt) {
    rotate(vec3(0, 90 * dt, 0));   // 90 degrees per second
}"#,
            ),
            Text("Saving in the Script Editor checks for mistakes and shows the line. Mistakes found while playing are shown on screen and in the Output Log, and stop only that script."),
        ],
    },
    Topic {
        title: "Callbacks",
        items: &[
            Text("Write only the ones you need."),
            Api("fn begin_play()", "Once, when Play starts or when the actor is spawned. Set things up here."),
            Api("fn tick(dt)", "Every frame. dt is the seconds since the last frame: multiply speeds by it."),
            Api("fn on_hit(other)", "Something solid bumped into this actor, or this actor into it. other is its id."),
            Api("fn on_overlap(other)", "Something entered this actor's trigger volume (Collision: Overlap), or this actor entered one."),
            Api("fn end_play()", "The actor is destroyed, or the game stopped."),
            Api("fn on_hover_start(), fn on_hover_end()", "UI actors: the mouse cursor moved onto it / off it. See \"Mouse cursor & buttons\"."),
            Api("fn on_click(button)", "UI actors: clicked. button is \"left\", \"right\" or \"middle\"."),
            Text("Variables made with let at the top of the script (outside any fn) are its memory: every function can read and change them, they keep their values between frames, and each actor with the script has its own copy."),
            Code(
                r#"let open = false;

fn on_overlap(other) {
    if !open && is_player(other) {
        open = true;
        print("The door opens!");
    }
}

fn tick(dt) {
    if open && position().y < 4.0 {
        translate(vec3(0, 2 * dt, 0));   // slide up
    }
}"#,
            ),
        ],
    },
    Topic {
        title: "Language basics",
        items: &[
            Code(
                r#"let speed = 5.0;             // a variable
speed += 1;                  // numbers: 1 and 1.0 both work
let name = "Door";           // text
if speed > 3 && name == "Door" { ... } else { ... }
for i in 0..10 { ... }       // 0 to 9
while x < 5 { x += 1; }
let list = [1, 2, 3];        // arrays: list.len(), list.push(4), list[0]
fn helper(a, b) { a + b }    // your own functions (the last value is returned)
// a note           /* a longer note */"#,
            ),
            Text("Math: abs, floor, round, sqrt, sin, cos (radians), min, max, PI(). Also clamp(v, lo, hi), random() (0 to 1), random(lo, hi) and lerp (below)."),
            Text("Text: \"Score: \" + score() joins text and numbers."),
            Text("let inside a function is just for that call; let at the top of the script keeps its value (see Callbacks). this.name also works as memory, but must be set before it's read."),
        ],
    },
    Topic {
        title: "Vec3",
        items: &[
            Api("vec3(x, y, z)", "A point or direction. Y is up."),
            Api("v.x, v.y, v.z", "Read or change one part: let p = position(); p.y += 1; set_position(p);"),
            Api("a + b, a - b, v * 2, v / 2, -v", "Math on vectors."),
            Api("v.length(), v.normalize()", "Length; the same direction with length 1."),
            Api("distance(a, b), dot(a, b), cross(a, b)", "Distance between points, and the usual vector math."),
            Api("lerp(base, target, ratio)", "Moves ratio of the way from base to target per 1/60 s, locked to the frame rate so it looks the same at any FPS. Works on numbers and Vec3s. Call it every frame for smooth following and easing: set_position(lerp(position(), goal, 0.1));"),
        ],
    },
    Topic {
        title: "This actor",
        items: &[
            Text("These work on the actor the script is attached to. Most also take an actor id first to work on another one: position() / position(door)."),
            Api("me()", "This actor's id."),
            Api("name()", "Its name."),
            Api("time()", "Seconds since Play started."),
            Api("position(), set_position(v)", "Where it is; teleport."),
            Api("translate(v)", "Move by an offset (world space)."),
            Api("rotation(), set_rotation(v), rotate(v)", "Rotation in degrees (x pitch, y yaw, z roll). It turns around the pivot (Details > Transform), so a door with its pivot on its side swings on its hinge."),
            Api("scale(), set_scale(v)", "Size."),
            Api("forward(), right(), up()", "The directions it faces."),
            Api("hide(), show(), is_hidden()", "Visibility while playing."),
            Api("set_color(r, g, b), set_glow(amount)", "Color (0 to 1 each) and glow."),
            Api("set_texture_offset(x, y), texture_offset()", "Slide the texture (in copies of it). Add a little every frame to scroll it, for conveyors, water or lava: let o = texture_offset(); set_texture_offset(o.x + 0.5 * dt, o.y);"),
            Api("has_tag(\"Enemy\")", "Does it have that tag?"),
            Api("destroy_self()", "Remove this actor (end_play runs)."),
            Api("respawn()", "Back to where it started."),
            Code(
                r#"rotate(vec3(0, 90 * dt, 0));                   // spin
set_scale(scale() * (1 + dt));                // grow
set_color(1, 0, 0);                            // red"#,
            ),
        ],
    },
    Topic {
        title: "Animation & bones",
        items: &[
            Text("Give an actor clips in Details > + Component > Animation, then key them in the Animation Editor (Help > Animation Editor). A clip can key Position, Rotation, Scale, Color, Light Intensity and every bone of a Rig (its rotation and its move). Pick an Autoplay clip to start it when the game starts."),
            Text("Clip names ignore upper/lower case. Each call also takes an actor id first to control another actor: play_animation(door, \"Open\")."),
            Api("play_animation(\"Walk\")", "Start a clip from its beginning. Switching from another clip blends over the Crossfade time set in Details. Playing the clip that's already playing does nothing."),
            Api("play_animation(id, \"Walk\", 0.5)", "The same, with your own crossfade in seconds (0 = snap)."),
            Api("transition_animation(\"Run\", 0.4), transition_animation(id, \"Run\", 0.4)", "Blend from whatever is playing into a clip over that many seconds, then keep playing it (0 = snap). Calling it again for the clip that is already playing does nothing, so it's safe to call every frame."),
            Api("stop_animation()", "Freeze on the current pose."),
            Api("set_animation_speed(2.0)", "1 is normal, 2 twice as fast, 0 pauses, negative plays backwards."),
            Api("is_animation_playing(), is_animation_playing(id, \"Jump\")", "Is a clip (or that clip) still playing? Clips without Loop stop at their end."),
            Api("animation_name(), animation_time()", "The current clip and how many seconds into it."),
            Api("set_bone_rotation(\"Arm\", vec3(0, 0, 45)), bone_rotation(\"Arm\")", "Pose one bone of a rigged mesh yourself (degrees from its rest pose). A playing clip that keys the same bone overrides it."),
            Api("bone_position(\"Hand.R\"), bone_position(id, \"Hand.L\")", "Where the tip of a bone is in the world right now (follows animation and VR takes). Without a rig, or if the bone isn't found, it gives the actor's position."),
            Api("set_bone_offset(\"Hips\", vec3(0, -0.2, 0)), set_bone_offset(id, \"Hips\", x, y, z), bone_offset(\"Hips\")", "Move one bone away from its rest place; its children and the mesh around it follow. Measured in its parent bone's space, before the actor's scale."),
            Code(
                r#"fn tick(dt) {
    // walk while moving, idle when still
    if velocity().length() > 0.5 {
        transition_animation("Walk", 0.2);
    } else {
        transition_animation("Idle", 0.3);
    }
}

fn on_overlap(other) {
    if is_player(other) && !is_animation_playing(me(), "Open") {
        play_animation(me(), "Open");
    }
}"#,
            ),
        ],
    },
    Topic {
        title: "Physics & movement",
        items: &[
            Text("Actors with Physics (Details > + Component > Physics) fall, bounce and get pushed. Move them with velocity instead of set_position so collisions still work."),
            Api("velocity(), set_velocity(v)", "Velocity in m/s (zero without physics)."),
            Api("grounded()", "Standing on something?"),
            Code(
                r#"// Jump when standing on something
if grounded() && action_pressed("Jump") {
    let v = velocity();
    v.y = 8.0;
    set_velocity(v);
}"#,
            ),
        ],
    },
    Topic {
        title: "Input",
        items: &[
            Api("action_down(\"Jump\"), action_pressed(\"Jump\")", "Held / pressed this frame. Actions: MoveForward, MoveBack, MoveLeft, MoveRight, Jump (Space), Fire (left mouse, F), Interact (E)."),
            Api("key_down(\"E\"), key_pressed(\"Space\")", "Any key by name: \"A\"..\"Z\", \"1\", \"Space\", \"Enter\", \"Escape\", \"Tab\", \"Up\", \"Down\", \"Left\", \"Right\"..."),
            Api("mouse_down(\"Left\"), mouse_pressed(\"Right\")", "Mouse buttons: Left, Right, Middle."),
        ],
    },
    Topic {
        title: "Looking at & interacting",
        items: &[
            Text("The player is \"looking at\" an actor when it's in the middle of the screen (under the crosshair)."),
            Api("is_looked_at()", "The player looks at this actor and is within 3 meters: close enough to use it."),
            Api("is_looked_at(meters)", "The same, with your own reach."),
            Api("looking_at()", "The id of what the player looks at (any distance), or -1."),
            Api("prompt(\"Press E to open\")", "A hint under the crosshair this frame. Call it every frame you want it shown."),
            Code(
                r#"fn tick(dt) {
    if is_looked_at() {
        prompt("Press E to open");
        if action_pressed("Interact") {   // E
            rotate(vec3(0, 90, 0));
        }
    }
}"#,
            ),
        ],
    },
    Topic {
        title: "Other actors",
        items: &[
            Text("Actors are numbers (ids). find and player give -1 when there's nothing."),
            Api("find(\"Door\")", "An actor by name."),
            Api("find_tagged(\"Enemy\")", "Every actor with a tag (an array)."),
            Api("player()", "The player."),
            Api("exists(id)", "Still in the level?"),
            Api("name(id), is_player(id), has_tag(id, \"Enemy\")", "About another actor."),
            Api("distance_to(id)", "Meters from this actor to it."),
            Api("position(id), set_position(id, v), hide(id) ...", "Most functions in This actor take an id first."),
            Api("destroy(id), respawn(id)", "Remove it; send it back to its start."),
            Code(
                r#"let p = player();
if p >= 0 && distance_to(p) < 5 {
    print("Too close!");
}
for enemy in find_tagged("Enemy") {
    hide(enemy);
}"#,
            ),
        ],
    },
    Topic {
        title: "Spawning",
        items: &[
            Api("spawn_prefab(\"Ball\", position)", "Spawns a prefab (Place Actors names: Ball, Coin, Cube...) and gives its id."),
            Code(
                r#"if action_pressed("Fire") {
    let ball = spawn_prefab("Ball", position() + forward() * 2 + vec3(0, 1, 0));
    set_velocity(ball, forward() * 15);
}"#,
            ),
        ],
    },
    Topic {
        title: "Variables",
        items: &[
            Text("Details > + Variable adds numbers to an actor that you can tweak in the editor without touching the script."),
            Api("get_var(\"speed\", 5)", "This actor's variable (5 if it doesn't have one)."),
            Api("set_var(\"speed\", 8)", "Change it."),
            Api("get_var(id, \"hp\", 100), set_var(id, \"hp\", 50)", "Another actor's."),
            Api("get_global(\"keys\"), set_global(\"keys\", 2)", "Shared by every script, and kept when the level changes."),
        ],
    },
    Topic {
        title: "UI: text, images, panels",
        items: &[
            Text("Place Actors > UI adds flat things drawn over the game: Text, Image, Panel (a colored box for backgrounds and bars), Button, Slider and Checkbox. Drag them in the viewport to move them; Details sets the text, image, size, color, anchor and layer."),
            Api("ui_value(id), set_ui_value(id, v)", "A Slider's position (0 to 1) or a Checkbox (1 = ticked). Buttons call on_click in their own script. The cursor must be showing (show_cursor())."),
            Text("Sizes are pixels on a 1080p screen and scale with the window. The anchor pins it to a corner, an edge or the center, so it stays there at any size."),
            Api("set_text(id, \"Score: \" + score())", "Change a Text's words (numbers work too). get_text(id) reads them."),
            Api("hide(id), show(id)", "Hide or show it. Tick Hidden at Start in Details to keep it hidden until show()."),
            Api("set_ui_offset(id, x, y), ui_offset(id)", "Move it (pixels from its anchor; x right, y down)."),
            Api("set_ui_size(id, w, h)", "Resize an Image or Panel: a health bar is a Panel whose width you change."),
            Api("set_ui_color(id, r, g, b), set_opacity(id, a)", "Color (0 to 1 each) and see-through-ness (0 to 1)."),
            Api("set_image(id, \"Textures/heart.png\")", "Change an Image's picture."),
            Api("set_ui_angle(id, degrees), ui_angle(id)", "Turn it clockwise around its center: spinning icons, tilted labels, a clock hand."),
            Api("set_ui_layer(id, n), ui_layer(id)", "Drawing order: higher layers draw on top (Details > Order sets the same numbers)."),
            Api("set_ui_blend(id, \"add\")", "Blend mode of an Image or Panel: \"normal\", \"add\", \"multiply\" or \"screen\"."),
            Api("set_ui_radius(id, pixels)", "Rounded corners of a Panel (big = a circle or a pill)."),
            Api("spawn_prefab(\"Panel\", vec3(0, 0, 0))", "Makes a new UI actor while playing (also \"Text\", \"Image\"): sparks, damage numbers, pop-ups. Remove it with destroy(id)."),
            Api("set_ui_blur(id, pixels)", "Blur an Image (0 = sharp): soften a background, pulse a glow."),
            Api("set_ui_flip(id, x, y)", "Mirror an Image left-right (x) and/or upside down (y): turn a character to face the other way."),
            Api("set_ui_tiling(id, x, y), set_ui_velocity(id, vx, vy)", "Repeat an Image across (x) and/or down (y) instead of stretching it, and scroll it (pixels per second): moving backgrounds, scrolling stripes."),
            Text("Without an id they work on the script's own actor, so a script on a Text can just call set_text(...)."),
            Code(
                r#"// On any actor: keep a Text called "ScoreLabel" up to date.
fn tick(dt) {
    set_text(find("ScoreLabel"), "Score: " + score());
}

// A health bar: a Panel called "HealthBar", 400 px wide when full.
let hp = 100;

fn on_hit(other) {
    hp = max(hp - 10, 0);
    set_ui_size(find("HealthBar"), 4 * hp, 30);
}"#,
            ),
        ],
    },
    Topic {
        title: "Sound & music",
        items: &[
            Text("Sound files (MP3, OGG, WAV, FLAC) live in Sounds/ in your data folder: drag them onto the editor window to import them. They show in the Content Browser (click one to listen) and go into exported games."),
            Text("No code: Place Actors > Audio > Sound (or drag a sound from the Content Browser into the level). Details > Sound picks the file, Volume, Pitch, Loop, Play on Start, Fade In, Music (keeps playing into the next level) and 3D Range (fades out with distance from the camera)."),
            Text("Paths are like \"Sounds/door.mp3\". Volumes: 0 = silent, 1 = as recorded. Fades are in seconds."),
            Api("play_sound(path), play_sound(path, volume), play_sound(path, volume, pitch)", "Plays a sound once. Returns its id (for stop_sound). pitch: 1 = normal, 2 = higher and faster."),
            Api("play_sound_at(path, position), play_sound_at(path, position, volume, range), play_sound_at(path, position, volume, range, pitch)", "Plays a sound once from a spot in the world: quieter the farther the camera is, silent past range metres (20 if left out). Good for footsteps and impacts."),
            Api("stop_sound(id), stop_sound(id, fade)", "Stops a sound from play_sound."),
            Api("sound_playing(id)", "Is it still playing?"),
            Api("play_music(path), play_music(path, fade), play_music(path, fade, volume)", "Plays looping music, fading in; music already playing fades out at the same time. Music keeps playing when the level changes."),
            Api("stop_music(), stop_music(fade)", "Stops the music (fading out)."),
            Api("music_playing()", "Is music playing?"),
            Api("set_music_volume(v), set_master_volume(v)", "0..1: all music / everything (for a settings menu)."),
            Api("play_audio(), play_audio(id)", "Plays this (or that) actor's Sound component, from the start. Use it with Play on Start off."),
            Api("stop_audio(), stop_audio(id), stop_audio(id, fade)", "Stops an actor's sound."),
            Api("audio_playing(), audio_playing(id)", "Is the actor's sound playing (and not fading out)?"),
            Api("set_audio_volume(v), set_audio_volume(id, v)", "Changes an actor's sound volume (also while playing)."),
            Api("set_audio_sound(id, path)", "Changes which file an actor's Sound plays (next time it starts)."),
            Code(
                r#"// Door.rhai: a creak when the player touches the door.
fn on_overlap(other) {
    if is_player(other) {
        play_sound("Sounds/creak.mp3", 0.8, random(0.9, 1.1));
    }
}

// MainMenu.rhai: music that fades in, and out when a level starts.
fn begin_play() { play_music("Sounds/menu.ogg", 2.0); }
fn on_click(button) { stop_music(1.0); }"#,
            ),
        ],
    },
    Topic {
        title: "Mouse cursor & buttons",
        items: &[
            Text("For menus and point-and-click: tick World Settings > Show Cursor (or call show_cursor()). The cursor then shows and the mouse doesn't turn the camera. World Settings > Pause Menu off stops Esc from opening the built-in pause menu, so you can make your own."),
            Text("Any UI actor (Text, Image, Panel) becomes a button by giving it a script with these callbacks. The topmost UI actor with a script under the cursor gets them; UI without scripts (fog, frames, backgrounds) doesn't block it. They only happen while the cursor shows."),
            Api("fn on_hover_start()", "The cursor moved onto this UI actor: highlight it."),
            Api("fn on_hover_end()", "The cursor moved off it: put it back."),
            Api("fn on_click(button)", "It was clicked. button is \"left\", \"right\" or \"middle\"."),
            Api("is_hovered(), is_hovered(id)", "Is the cursor over this (or that) UI actor right now?"),
            Api("hovered()", "The topmost UI actor under the cursor (with or without a script), or -1."),
            Api("mouse_position()", "Where the cursor is, in UI pixels from the top-left of a 1080p screen (like UI offsets). .x and .y."),
            Api("show_cursor(), hide_cursor(), cursor_visible()", "Show or hide the cursor while playing (overrides World Settings until the level changes). Hidden: the mouse looks around."),
            Text("mouse_pressed(\"left\") and mouse_down(\"right\") (Input) work anywhere, cursor or not."),
            Code(
                r#"// On the "Begin" Text of a main menu: a button.
let next_level = "Level1";   // the level to start
fn on_hover_start() {
    set_ui_color(1, 0.35, 0.3);     // brighter red
    set_ui_blur(0);
}

fn on_hover_end() {
    set_ui_color(0.85, 0.08, 0.06); // back to normal
}

fn on_click(button) {
    if button == "left" {
        load_level(next_level);
    }
}"#,
            ),
            Code(
                r#"// On any actor: your own Esc menu (World Settings > Pause Menu off).
// (The game keeps running behind it: scripts decide what stops.)
// "PauseMenu" is a Panel with Hidden at Start ticked.
let paused = false;

fn tick(dt) {
    if key_pressed("esc") {
        paused = !paused;
        if paused { show(find("PauseMenu")); show_cursor(); }
        else { hide(find("PauseMenu")); hide_cursor(); }
    }
}"#,
            ),
        ],
    },
    Topic {
        title: "Raycasts & line of sight",
        items: &[
            Text("Shoot an invisible line and find the first thing it hits. It skips the actor running the script."),
            Api("raycast(from, direction), raycast(from, direction, max)", "Returns a map: hit (true/false), actor (id or -1), distance, point (Vec3) and normal (which way the surface faces)."),
            Code(
                r#"fn tick(dt) {
    if action_pressed("Fire") {
        let h = raycast(position(), forward(), 50);
        if h.hit {
            spawn_decal("Textures/bullet_hole", h.point, h.normal, 0.3, 20);
            spawn_particles("Sparks", h.point, 0.2);
        }
    }
}"#,
            ),
            Api("line_of_sight(a, b)", "true if nothing solid is between actor a and actor b."),
            Api("ground_height(point)", "The height of whatever is below that point (terrain, floors)."),
        ],
    },
    Topic {
        title: "Saving & loading",
        items: &[
            Text("Saves go in your user folder (Saves/), one file per slot name."),
            Api("save_game(slot)", "Saves the score, globals and every actor (where they are, their vars, hidden or not)."),
            Api("load_game(slot)", "Loads it on the next frame, switching level first if needed. Returns false if there's no such save."),
            Api("has_save(slot), delete_save(slot), save_slots()", "Check, delete or list saves."),
            Api("save_value(key, value), load_value(key, default)", "Keep one setting or number forever, e.g. save_value(\"volume\", 0.8)."),
        ],
    },
    Topic {
        title: "Gamepad",
        items: &[
            Text("Xbox, PlayStation and most other controllers work without setup. The left stick moves, A jumps, RT fires, X interacts, the right stick looks around, clicking the left stick sprints, B crouches, Start pauses."),
            Api("gamepad_connected(), gamepad_name()", "Is one plugged in, and what it's called."),
            Api("gamepad_down(button), gamepad_pressed(button)", "Buttons: A, B, X, Y, LB, RB, LT, RT, Start, Back, LS, RS, DpadUp, DpadDown, DpadLeft, DpadRight."),
            Api("gamepad_stick(\"left\" or \"right\")", "A Vec3 with x and y from -1 to 1."),
            Api("gamepad_trigger(\"left\" or \"right\")", "How far the trigger is pressed, 0 to 1."),
            Api("rumble(strength, seconds)", "Shakes the controller, if it can."),
            Text("action_down(\"Jump\") and the other actions already include the gamepad buttons."),
        ],
    },
    Topic {
        title: "Particles & decals",
        items: &[
            Api("spawn_particles(preset, point), spawn_particles(preset, point, seconds)", "Presets: Smoke, Fire, Sparks, Dust, Rain, Snow, Explosion, Magic. Returns its id. Explosion removes itself; give the others seconds or they keep going."),
            Api("emit_particles(count), emit_particles(id, count)", "A burst of particles right now."),
            Api("set_particles(on), set_particles(id, on)", "Start or stop it emitting."),
            Api("spawn_decal(texture, point, normal, size), spawn_decal(..., seconds)", "Sticks an image flat on a surface, like a bullet hole or a splat. Use a PNG with see-through parts."),
        ],
    },
    Topic {
        title: "Pathfinding",
        items: &[
            Text("Walks around walls and up small steps. The Follow Player behavior can do it too (Find Path)."),
            Api("walk_to(point, speed), walk_to(id, point, speed)", "Starts walking there. Returns false if there's no way."),
            Api("is_walking(), stop_walking()", "Still on the way? Stop now."),
            Api("find_path(from, to)", "The list of points of the path, if you want to move along it yourself."),
        ],
    },
    Topic {
        title: "Ragdolls & animation blending",
        items: &[
            Api("ragdoll(), ragdoll(id), ragdoll(id, push)", "Goes limp and falls. Rigged meshes flop bone by bone; others topple over. push is a Vec3 to knock it."),
            Api("stop_ragdoll(), is_ragdoll()", "Stand back up (pose resets)."),
            Api("set_animation_blend(clip, weight)", "Mixes a second clip over the playing one, 0 to 1, kept in step. Walk + run: set_animation_blend(\"Run\", speed / 10)."),
            Api("clear_animation_blend()", "Back to just the playing clip."),
        ],
    },
    Topic {
        title: "Score, HUD & messages",
        items: &[
            Api("print(\"Hello\")", "A message on screen for a few seconds (and in the Output Log)."),
            Api("debug(\"x = \" + x)", "Only in the Output Log."),
            Api("add_score(10), score()", "The score (Pickups add to it too)."),
            Api("hud(\"Health\", 100)", "Shows Health: 100 at the top left. Call it again to change it."),
            Api("banner(\"You Win!\"), hide_banner()", "A big message in the middle."),
            Api("restart_level()", "Start the level over."),
            Api("load_level(\"level2\")", "Switch level (\"Levels/level2.ron\", \"level2.ron\" and \"level2\" all work). Score and globals carry over. Levels named like this go into exported games."),
        ],
    },
    Topic {
        title: "Behaviors (no code)",
        items: &[
            Text("Add these from Details > + Add Behavior."),
            Api("Rotate { speed }", "Spins constantly (degrees per second on each axis)."),
            Api("Bob { height, speed }", "Floats up and down."),
            Api("MoveBackAndForth { offset, seconds }", "Moving platforms, doors, elevators."),
            Api("PlayerMovement", "WASD / arrows + Space, Shift sprints, Ctrl or C crouches. Makes the actor the player."),
            Api("FollowPlayer { speed, range, pathfind }", "Walks toward the player when close. pathfind walks around walls."),
            Api("Pickup { points }", "Collected by the player: adds score and disappears."),
            Api("Hazard", "Touching it sends the player back to the start."),
            Api("Goal { message, next_level }", "Touching it finishes the level. Set Next Level to move on to another level."),
            Api("JumpPad { strength }", "Launches anything that touches it."),
            Api("Spawner { prefab, interval, max }", "Spawns a prefab (or a copy of a \"Template\" actor) every few seconds."),
            Api("Lifetime { seconds }", "Destroys the actor after a while."),
            Api("HoldInView { offset }", "Keeps the actor in front of the camera, like a first-person gun. Give it Collision None."),
        ],
    },
    Topic {
        title: "Rust scripts (advanced)",
        items: &[
            Text("If you build RustEZ from its source with Rust installed, you can also write scripts in Rust and register them in your own main(): see examples/custom_scripts.rs. They show up in + Script like the others, and run faster, but need a rebuild after every change. Rhai scripts in Scripts/ need nothing."),
        ],
    },
];

#[derive(Default)]
pub struct ScriptHelp {
    topic: usize,
    search: String,
}

impl ScriptHelp {
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("Search");
            ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("e.g. velocity, spawn, hud").desired_width(220.0));
            if !self.search.is_empty() && ui.small_button("Clear").clicked() {
                self.search.clear();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button("📖 Learn Script Syntax")
                    .on_hover_text(format!(
                        "Opens the Rhai book in your browser:\n{RHAI_BOOK}\n\nScripts are written in Rhai, a simple language that looks like Rust. The book explains all of it: variables, if, loops, functions, arrays and maps."
                    ))
                    .clicked()
                {
                    open_url(RHAI_BOOK);
                }
            });
        });
        ui.separator();
        let query = self.search.trim().to_lowercase();
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(170.0);
                for (i, t) in TOPICS.iter().enumerate() {
                    if ui.selectable_label(query.is_empty() && self.topic == i, t.title).clicked() {
                        self.topic = i;
                        self.search.clear();
                    }
                }
            });
            ui.separator();
            ui.vertical(|ui| {
            ui.set_width(ui.available_width().max(300.0));
            egui::ScrollArea::vertical().id_salt("script_help_scroll").auto_shrink([false, false]).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if query.is_empty() {
                    let t = &TOPICS[self.topic.min(TOPICS.len() - 1)];
                    ui.heading(t.title);
                    ui.add_space(4.0);
                    for item in t.items {
                        show_item(ui, item);
                    }
                } else {
                    let mut any = false;
                    for t in TOPICS {
                        let hits: Vec<&Item> = t.items.iter().filter(|i| matches(i, &query)).collect();
                        if hits.is_empty() {
                            continue;
                        }
                        any = true;
                        ui.label(RichText::new(t.title).strong().color(Color32::from_rgb(255, 170, 60)));
                        for item in hits {
                            show_item(ui, item);
                        }
                        ui.add_space(8.0);
                    }
                    if !any {
                        ui.label(RichText::new("Nothing found.").weak());
                    }
                }
            });
            });
        });
    }
}

fn matches(item: &Item, q: &str) -> bool {
    match item {
        Text(t) | Code(t) => t.to_lowercase().contains(q),
        Api(s, d) => s.to_lowercase().contains(q) || d.to_lowercase().contains(q),
    }
}

fn show_item(ui: &mut egui::Ui, item: &Item) {
    match item {
        Text(t) => {
            ui.label(*t);
            ui.add_space(4.0);
        }
        Api(sig, desc) => {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(*sig).monospace().color(Color32::from_rgb(140, 200, 255)));
                ui.label(RichText::new(*desc).weak());
            });
            ui.add_space(2.0);
        }
        Code(code) => {
            egui::Frame::NONE
                .fill(Color32::from_gray(22))
                .inner_margin(8.0)
                .corner_radius(4.0)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::horizontal().id_salt(code.as_ptr() as usize).show(ui, |ui| {
                        ui.add(egui::Label::new(RichText::new(*code).monospace().size(12.0)).wrap_mode(egui::TextWrapMode::Extend));
                    });
                });
            if ui.small_button("Copy code").clicked() {
                ui.ctx().copy_text(code.to_string());
            }
            ui.add_space(6.0);
        }
    }
}
