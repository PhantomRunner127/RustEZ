
fn main() {
    std::fs::create_dir_all("assets").unwrap();
    std::fs::write("assets/rustez.ico", rustez::icon::ico()).unwrap();
    for size in [256, 64, 32, 16] {
        std::fs::write(format!("assets/icon_{size}.png"), rustez::icon::png(size)).unwrap();
    }
    std::fs::write("assets/icon_1024.png", rustez::icon::png(1024)).unwrap();
    println!("Wrote assets/rustez.ico and assets/icon_*.png");
}
