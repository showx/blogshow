fn main() {
    if let Err(err) = blogshow::launch() {
        eprintln!("错误: {err:#}");
        std::process::exit(1);
    }
}
