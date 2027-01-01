fn main() {
    for name in ["AppKit", "QuartzCore", "Carbon", "CoreAudio", "IOKit", "ApplicationServices", "ServiceManagement"] {
        println!("cargo:rustc-link-lib=framework={name}");
    }
}
