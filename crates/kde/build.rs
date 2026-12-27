//! Builds what the interface needs from KDE. It replaces `ui/gnome.cpp`, which has the same functions.

use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").unwrap() != "linux" {
        return;
    }
    println!("cargo:rerun-if-env-changed=QMAKE");
    for file in ["kde.cpp", "ui.h"] {
        println!("cargo:rerun-if-changed=../../ui/{file}");
    }
    let qmake = env::var_os("QMAKE").unwrap_or("qmake6".into());
    let output =
        Command::new(qmake).args(["-query", "QT_INSTALL_HEADERS"]).output().expect("qmake6 is needed");
    let headers = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    let mut build = cc::Build::new();
    build.cpp(true).std("c++20").flag_if_supported("-fPIC").cargo_metadata(false);
    // Not our code, so its warnings don't matter.
    let modules =
        ["", "QtCore", "QtGui", "QtQml", "QtQuick", "QtNetwork", "QtDBus"].map(|module| headers.join(module));
    let others = ["KF6/KGuiAddons", "KF6/KWindowSystem", "LayerShellQt"];
    // Ubuntu puts Qt under a multiarch directory, but KDE directly under /usr/include.
    let include = headers.parent().unwrap();
    let kde = if include.join("KF6").exists() { include } else { include.parent().unwrap() };
    for folder in modules.into_iter().chain(others.map(|library| kde.join(library))) {
        build.flag("-isystem").flag(folder.to_str().unwrap());
    }
    build.file("../../ui/kde.cpp").compile("ui_kde");
    println!("cargo:rustc-link-search=native={}", env::var("OUT_DIR").unwrap());
    println!("cargo:rustc-link-lib=static:+whole-archive=ui_kde");
    for library in
        ["LayerShellQtInterface", "KF6GuiAddons", "KF6WindowSystem", "Qt6DBus", "Qt6Gui", "Qt6Core", "stdc++"]
    {
        println!("cargo:rustc-link-lib={library}");
    }
}
