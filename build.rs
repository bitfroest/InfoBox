fn main() {
    // Icon in die Exe einbetten (Explorer, Taskleiste)
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "InfoBox");
        res.set("FileDescription", "InfoBox - Dateiinformationen");
        if let Err(e) = res.compile() {
            // Ohne Resource-Compiler trotzdem bauen, nur ohne Exe-Icon.
            println!("cargo:warning=Icon konnte nicht eingebettet werden: {e}");
        }
    }
    println!("cargo:rerun-if-changed=assets/icon.ico");
}
