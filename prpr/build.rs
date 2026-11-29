fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("ios") && std::env::var_os("CARGO_FEATURE_VIDEO").is_some() {
        println!("cargo:rerun-if-changed=src/chart_video/encoder_ios.m");
        cc::Build::new()
            .file("src/chart_video/encoder_ios.m")
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .compile("phira-video-ios");
        for framework in ["AVFoundation", "AudioToolbox", "CoreVideo", "CoreMedia", "Foundation"] {
            println!("cargo:rustc-link-lib=framework={framework}");
        }
    }
}
