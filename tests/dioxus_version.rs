//! Whether everything that names a version of Dioxus names the same one. See
//! `packaging/scripts/set-dioxus-version.sh`, which moves them together.

/// The version after `before` in each line of a file that has it.
fn named_after(file: &str, before: &str) -> Vec<String> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(file);
    let text = std::fs::read_to_string(path).expect("the file is part of the repository");
    text.lines()
        .filter_map(|line| line.split_once(before))
        .map(|(_, rest)| {
            rest.trim_start_matches([' ', '"', '=', ':'])
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
                .collect()
        })
        .collect()
}

#[test]
fn every_pin_of_dioxus_names_the_same_version() {
    let pins = [
        ("Cargo.toml", "dioxus = { version = "),
        ("Cargo.toml", "dioxus-ssr = { version = "),
        ("Cargo.toml", "dioxus-liveview = { version = "),
        ("vendor/dioxus-vdom/Cargo.toml", "version = \"="),
        (".github/workflows/dioxus.yml", "  DIOXUS_CLI_VERSION:"),
        (".github/workflows/release.yml", "  DIOXUS_CLI_VERSION:"),
        (".github/workflows/flatpak.yml", "  DIOXUS_CLI_VERSION:"),
        ("Dockerfile", "ARG DIOXUS_CLI_VERSION="),
        ("README.md", "dioxus-cli --version "),
    ];
    let expected = named_after("Cargo.toml", "dioxus = { version = ");
    assert_eq!(expected.len(), 1);

    for (file, before) in pins {
        let named = named_after(file, before);
        assert!(!named.is_empty(), "{file} no longer says “{before}”");
        for version in named {
            assert_eq!(version, expected[0], "{file}, after “{before}”");
        }
    }
}
