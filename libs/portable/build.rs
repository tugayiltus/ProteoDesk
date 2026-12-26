fn main() {
    #[cfg(windows)]
    {
        use std::io::Write;
        let mut res = winres::WindowsResource::new();
        res.set_icon("../../res/icon.ico")
            .set_language(winapi::um::winnt::MAKELANGID(
                winapi::um::winnt::LANG_ENGLISH,
                winapi::um::winnt::SUBLANG_ENGLISH_US,
            ))
            .set_manifest_file("../../res/manifest.xml");
        match compile_in_order(&mut res) {
            Err(e) => {
                write!(std::io::stderr(), "{}", e).unwrap();
                std::process::exit(1);
            }
            Ok(_) => {}
        }
    }
}

/// winres keeps the version texts in a `HashMap` and writes them in another order each time, so two builds of the
/// same source would differ.
#[cfg(windows)]
fn compile_in_order(res: &mut winres::WindowsResource) -> std::io::Result<()> {
    let folder = std::env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    let path = std::path::Path::new(&folder).join("ordered.rc");
    res.write_resource_file(&path)?;
    let text = std::fs::read_to_string(&path)?;
    let mut lines: Vec<&str> = text.lines().collect();
    let is_value = |line: &str| line.trim_start().starts_with("VALUE ");
    for block in lines.split_mut(|line| !is_value(line)) {
        block.sort_unstable();
    }
    std::fs::write(&path, lines.join("\n") + "\n")?;
    res.set_resource_file(&path.to_string_lossy());
    res.compile()
}
