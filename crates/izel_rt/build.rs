fn main() {
    println!("cargo::rustc-check-cfg=cfg(izel_rt_static)");
    println!("cargo::rustc-cfg=izel_rt_static");
}
