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

    let system = env::var("CARGO_CFG_TARGET_OS").unwrap();
    let headers = folder("QT_INSTALL_HEADERS");
    let libraries = folder("QT_INSTALL_LIBS");
    let mut modules = vec!["Core", "Gui", "Qml", "Quick"];
    if system != "linux" {
        modules.push("Widgets");
        let icons = [&path(ui.join("desktop.qrc")), "--name", "desktop", "-o", &path(out.join("icons.cpp"))];
        run(&tools.join("rcc"), &icons);
    }
    let mut build = cc::Build::new();
    build.cpp(true).include(&out);
    if build.get_compiler().is_like_msvc() {
        build.std("c++20").flag("/Zc:__cplusplus").flag("/permissive-").flag("/utf-8").flag("/EHsc");
    } else {
        build.std("c++20").flag_if_supported("-fPIC");
    }
    // Not our code, so its warnings don't matter.
    let mut include = |folder: PathBuf| {
        if build.get_compiler().is_like_msvc() {
            build.flag("/external:W0").flag("/external:I").flag(path(folder));
        } else {
            build.flag("-isystem").flag(path(folder));
        }
    };
    include(headers.clone());
    for module in modules.iter().chain(&["QmlIntegration", "Network"]) {
        // On macOS they are in frameworks.
        let framework = libraries.join(format!("Qt{module}.framework/Headers"));
        include(if framework.exists() { framework } else { headers.join(format!("Qt{module}")) });
    }
    if system == "linux" {
        for library in ["KF6/KGuiAddons", "KF6/KWindowSystem", "LayerShellQt"] {
            include(headers.parent().unwrap().join(library));
        }
    }
    if system == "macos" {
        build.flag("-F").flag(path(libraries.clone())).flag("-fobjc-arc");
    }
    build.file(ui.join("ui.cpp"));
    match system.as_str() {
        "windows" => build.files([ui.join("desktop.cpp"), ui.join("windows.cpp"), out.join("icons.cpp")]),
        "macos" => build.files([ui.join("desktop.cpp"), ui.join("mac.mm"), out.join("icons.cpp")]),
        _ => build.file(ui.join("kde.cpp")),
    };
    build.compile("ui");

    println!("cargo:rustc-link-search={}", libraries.display());
    let native: &[&str] = match system.as_str() {
        "windows" => &["user32", "dwmapi", "version", "iphlpapi"],
        "macos" => &[
            "framework=AppKit",
            "framework=ApplicationServices",
            "framework=Carbon",
            "framework=ServiceManagement",
        ],
        _ => &["LayerShellQtInterface", "KF6GuiAddons", "KF6WindowSystem"],
    };
    native.iter().for_each(|library| link(library));
    if system == "macos" {
        println!("cargo:rustc-link-search=framework={}", libraries.display());
    }
    for module in modules.iter().rev() {
        link(&if system == "macos" { format!("framework=Qt{module}") } else { format!("Qt6{module}") });
    }
}

fn link(library: &str) {
    println!("cargo:rustc-link-lib={library}");
}
