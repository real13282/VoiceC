fn main() {
    cc::Build::new()
        .cpp(true)
        .file("cpp/signalsmith_wrapper.cpp")
        .include("vendor/signalsmith-stretch")
        .include("vendor")
        .flag_if_supported("/std:c++17")
        .flag_if_supported("/O2")
        .flag_if_supported("/EHsc")
        .flag_if_supported("-std=c++17")
        .flag_if_supported("-O3")
        .compile("signalsmith_stretch_ffi");

    println!("cargo:rerun-if-changed=cpp/signalsmith_wrapper.cpp");
    println!("cargo:rerun-if-changed=vendor/signalsmith-stretch/signalsmith-stretch.h");

    tauri_build::build();
}
