fn main() {
    for arg in std::env::args_os().skip(1).filter_map(|arg| arg.into_string().ok()) {
        if phira::queue_opened_file(&arg) {
            continue;
        }
        let arg = arg.trim().to_owned();
        if arg.contains("://") {
            phira::deeplink::set_deeplink(arg);
            break;
        }
    }
    phira::quad_main();
}
