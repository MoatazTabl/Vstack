//! Builds the interface in `ui/` with Qt.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

fn run(program: &Path, args: &[&str]) -> String {
    let output = Command::new(program).args(args).output();
    let output = output.unwrap_or_else(|error| panic!("{} is needed: {error}", program.display()));
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn main() {
    let ui = Path::new("../../ui");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    println!("cargo:rerun-if-env-changed=QMAKE");
    println!("cargo:rerun-if-changed=../../extension/position.js");
    println!("cargo:rerun-if-changed={}", ui.display());

    let qmake = env::var_os("QMAKE").map_or("qmake6".into(), PathBuf::from);
    let folder = |name: &str| PathBuf::from(run(&qmake, &["-query", name]));
    let tools = folder("QT_INSTALL_LIBEXECS");
    let path = |path: PathBuf| path.to_str().unwrap().to_string();
    run(&tools.join("moc"), &[&path(ui.join("ui.cpp")), "-o", &path(out.join("ui.moc"))]);
    let resources = ["-binary", "--no-compress", &path(ui.join("ui.qrc")), "-o", &path(out.join("ui.rcc"))];
    run(&tools.join("rcc"), &resources);
    assert!(fs::metadata(out.join("ui.rcc")).is_ok_and(|file| file.len() > 0));

    let headers = folder("QT_INSTALL_HEADERS");
    let modules = ["Core", "Gui", "Qml", "Quick"];
    let mut build = cc::Build::new();
    build.cpp(true).std("c++20").flag("-fPIC").include(&out).include(&headers);
    // Not our code, so its warnings don't matter.
    for module in modules.iter().chain(&["QmlIntegration", "Network"]) {
        build.flag("-isystem").flag(path(headers.join(format!("Qt{module}"))));
    }
    for library in ["KF6/KGuiAddons", "KF6/KWindowSystem", "LayerShellQt"] {
        build.flag("-isystem").flag(path(headers.parent().unwrap().join(library)));
    }
    build.file(ui.join("ui.cpp")).file(ui.join("kde.cpp")).compile("ui");
    println!("cargo:rustc-link-search={}", folder("QT_INSTALL_LIBS").display());
    for library in ["LayerShellQtInterface", "KF6GuiAddons", "KF6WindowSystem"] {
        println!("cargo:rustc-link-lib={library}");
    }
    modules.iter().rev().for_each(|module| println!("cargo:rustc-link-lib=Qt6{module}"));
}
