fn main() {
    #[cfg(target_arch = "x86_64")]
    {
        for (n, v) in [
            ("sse4.2", std::is_x86_feature_detected!("sse4.2")),
            ("popcnt", std::is_x86_feature_detected!("popcnt")),
            ("avx", std::is_x86_feature_detected!("avx")),
            ("avx2", std::is_x86_feature_detected!("avx2")),
            ("fma", std::is_x86_feature_detected!("fma")),
            ("bmi1", std::is_x86_feature_detected!("bmi1")),
            ("bmi2", std::is_x86_feature_detected!("bmi2")),
            ("lzcnt", std::is_x86_feature_detected!("lzcnt")),
            ("movbe", std::is_x86_feature_detected!("movbe")),
            ("f16c", std::is_x86_feature_detected!("f16c")),
            ("xsave", std::is_x86_feature_detected!("xsave")),
            ("avx512f", std::is_x86_feature_detected!("avx512f")),
        ] {
            println!("{n:8} {v}");
        }
    }
}
