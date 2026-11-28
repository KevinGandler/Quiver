// build.rs — läuft beim Bauen (nicht im fertigen Programm).
//
// Bettet in quiver.exe ein:
//   - das Programm-Icon (Explorer, Task-Manager, Autostart-Liste)
//   - Name, Version und Hersteller (z. B. "Quiver" statt "quiver.exe" im Task-Manager)

fn main() {
    println!("cargo:rerun-if-changed=assets/quiver.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return; // nur für Windows-Programme
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/quiver.ico");
    res.set("FileDescription", "Quiver");
    res.set("ProductName", "Quiver");
    res.set("CompanyName", "Kevin Gandler");
    res.set("LegalCopyright", "© 2026 Kevin Gandler — MIT-Lizenz");
    res.set("OriginalFilename", "quiver.exe");
    // Klappt das Einbetten nicht (z. B. Windows-SDK fehlt), baut das Programm trotzdem — nur ohne Icon
    if let Err(fehler) = res.compile() {
        println!("cargo:warning=Icon/Programm-Infos konnten nicht eingebettet werden: {fehler}");
    }
}
