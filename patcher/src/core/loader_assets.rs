pub(crate) const FILES: [(&str, &str); 6] = [
    ("index.js", include_str!("../../../loader/index.js")),
    (
        "mod-preload.js",
        include_str!("../../../loader/mod-preload.js"),
    ),
    ("discovery.js", include_str!("../../../loader/discovery.js")),
    ("registry.js", include_str!("../../../loader/registry.js")),
    ("resolver.js", include_str!("../../../loader/resolver.js")),
    ("package.json", include_str!("../../../loader/package.json")),
];
