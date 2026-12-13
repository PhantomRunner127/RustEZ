
#![windows_subsystem = "windows"]

use rustez::prelude::*;

fn main() {
    RustEZ::new("RustEZ")
        .level("Levels/demo.ron")
        .setup(rustez::app::demo_level)
        .run_editor();
}
