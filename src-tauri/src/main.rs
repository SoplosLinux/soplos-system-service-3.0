// Prevents an additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Privileged mode: this same binary, re-run by pkexec to apply one
    // validated request and exit. It never opens a window, so it must be
    // checked before anything else starts. See commands::privileged.
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 3 && args[1] == "--run-request" {
        std::process::exit(soplos_system_service_lib::run_request_file(&args[2]));
    }

    // Both fixes must be in place before GTK and the webview start, which is
    // why they live here and not in run(). WebKitGTK's DMA-BUF renderer can
    // leave the window blank on virtual GPUs, and turning it off makes
    // WebKitGTK 2.54 draw only the parts that change, so the window shows in
    // pieces. The renderer stays on and uses shared memory instead of the GPU.
    if soplos_system_service_lib::is_running_in_vm()
        && std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none()
        && std::env::var_os("WEBKIT_DMABUF_RENDERER_FORCE_SHM").is_none()
    {
        std::env::set_var("WEBKIT_DMABUF_RENDERER_FORCE_SHM", "1");
    }
    soplos_system_service_lib::fix_unreachable_input_method();

    soplos_system_service_lib::run()
}
