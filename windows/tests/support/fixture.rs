// Compiled by upgrade-test.ps1 into a disposable, lower version only.
// Exercise the real release parser and ZIP verifier with local bytes.
fn fetch(_: &str, _: usize, asset: bool) -> Result<Vec<u8>, String> {
    use std::{fs, io::Write};
    let _ = unused_network;
    let path = std::env::current_exe().unwrap();
    writeln!(
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path.with_file_name("requests.log"))
            .unwrap(),
        "{}",
        if asset { "download" } else { "check" }
    )
    .unwrap();
    fs::read(path.with_file_name(if asset { "fixture.zip" } else { "feed.json" }))
        .map_err(|e| e.to_string())
}
