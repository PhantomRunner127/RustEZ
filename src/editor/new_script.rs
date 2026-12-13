
use std::path::PathBuf;

pub fn type_name(input: &str) -> Option<String> {
    let mut out = String::new();
    for word in input.split(|c: char| !c.is_ascii_alphanumeric()) {
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            out.push(first.to_ascii_uppercase());
            out.extend(chars);
        }
    }
    out.chars().next().is_some_and(|c| c.is_ascii_alphabetic()).then_some(out)
}

pub fn create(name: &str) -> Result<PathBuf, String> {
    let file = crate::rhai_script::file(name);
    if file.exists() {
        return Err(format!("{} already exists", file.display()));
    }
    std::fs::create_dir_all(crate::rhai_script::SCRIPT_DIR).map_err(|e| e.to_string())?;
    std::fs::write(&file, template(name)).map_err(|e| e.to_string())?;
    Ok(file)
}

pub fn template(name: &str) -> String {
    format!(
        r#"// The "{name}" script. Attach it to actors: Details > + Script > {name}.
// Press F2 for everything a script can do. Lines starting with // are notes.

// Variables up here are this script's memory: every function can use and
// change them, and each actor with the script has its own copy.
let speed = 90.0;

// Runs once, when Play starts.
fn begin_play() {{
}}

// Runs every frame. dt is the seconds since the last frame.
fn tick(dt) {{
    // Examples (remove the // to try one):
    // rotate(vec3(0, speed * dt, 0));       // spin
    // if is_looked_at() {{
    //     prompt("Press E");
    //     if action_pressed("Interact") {{ print("You pressed E on me!"); }}
    // }}
}}

// Something bumped into this actor. other is its id.
fn on_hit(other) {{
}}
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(type_name("door opener").as_deref(), Some("DoorOpener"));
        assert_eq!(type_name("  spinning-coin 2 ").as_deref(), Some("SpinningCoin2"));
        assert_eq!(type_name("2fast"), None);
        assert_eq!(type_name("   "), None);
    }

    #[test]
    fn the_template_is_a_working_script() {
        crate::rhai_script::check(&template("Door")).unwrap();
    }
}
