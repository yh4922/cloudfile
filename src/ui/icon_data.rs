// 由 assets/icons/lucide 下的 lucide SVG 图标生成（ISC License）。
pub const ICONS: &[(&str, &[u8])] = &[
    (
        "arrow-left",
        include_bytes!("../../assets/icons/lucide/arrow-left.svg"),
    ),
    (
        "arrow-right",
        include_bytes!("../../assets/icons/lucide/arrow-right.svg"),
    ),
    (
        "arrow-up",
        include_bytes!("../../assets/icons/lucide/arrow-up.svg"),
    ),
    (
        "check",
        include_bytes!("../../assets/icons/lucide/check.svg"),
    ),
    (
        "chevron-down",
        include_bytes!("../../assets/icons/lucide/chevron-down.svg"),
    ),
    (
        "chevron-right",
        include_bytes!("../../assets/icons/lucide/chevron-right.svg"),
    ),
    (
        "circle",
        include_bytes!("../../assets/icons/lucide/circle.svg"),
    ),
    (
        "circle-check",
        include_bytes!("../../assets/icons/lucide/circle-check.svg"),
    ),
    (
        "cloud",
        include_bytes!("../../assets/icons/lucide/cloud.svg"),
    ),
    (
        "corner-left-up",
        include_bytes!("../../assets/icons/lucide/corner-left-up.svg"),
    ),
    ("cpu", include_bytes!("../../assets/icons/lucide/cpu.svg")),
    (
        "database",
        include_bytes!("../../assets/icons/lucide/database.svg"),
    ),
    ("dot", include_bytes!("../../assets/icons/lucide/dot.svg")),
    (
        "download",
        include_bytes!("../../assets/icons/lucide/download.svg"),
    ),
    (
        "external-link",
        include_bytes!("../../assets/icons/lucide/external-link.svg"),
    ),
    ("eye", include_bytes!("../../assets/icons/lucide/eye.svg")),
    (
        "eye-off",
        include_bytes!("../../assets/icons/lucide/eye-off.svg"),
    ),
    (
        "folder",
        include_bytes!("../../assets/icons/lucide/folder.svg"),
    ),
    (
        "folder-open",
        include_bytes!("../../assets/icons/lucide/folder-open.svg"),
    ),
    (
        "globe",
        include_bytes!("../../assets/icons/lucide/globe.svg"),
    ),
    (
        "hard-drive",
        include_bytes!("../../assets/icons/lucide/hard-drive.svg"),
    ),
    (
        "history",
        include_bytes!("../../assets/icons/lucide/history.svg"),
    ),
    (
        "house",
        include_bytes!("../../assets/icons/lucide/house.svg"),
    ),
    ("info", include_bytes!("../../assets/icons/lucide/info.svg")),
    (
        "key-round",
        include_bytes!("../../assets/icons/lucide/key-round.svg"),
    ),
    ("lock", include_bytes!("../../assets/icons/lucide/lock.svg")),
    (
        "minus",
        include_bytes!("../../assets/icons/lucide/minus.svg"),
    ),
    (
        "monitor",
        include_bytes!("../../assets/icons/lucide/monitor.svg"),
    ),
    (
        "network",
        include_bytes!("../../assets/icons/lucide/network.svg"),
    ),
    (
        "pencil",
        include_bytes!("../../assets/icons/lucide/pencil.svg"),
    ),
    ("play", include_bytes!("../../assets/icons/lucide/play.svg")),
    ("plug", include_bytes!("../../assets/icons/lucide/plug.svg")),
    ("plus", include_bytes!("../../assets/icons/lucide/plus.svg")),
    (
        "refresh-cw",
        include_bytes!("../../assets/icons/lucide/refresh-cw.svg"),
    ),
    (
        "rotate-cw",
        include_bytes!("../../assets/icons/lucide/rotate-cw.svg"),
    ),
    (
        "search",
        include_bytes!("../../assets/icons/lucide/search.svg"),
    ),
    (
        "server",
        include_bytes!("../../assets/icons/lucide/server.svg"),
    ),
    (
        "settings",
        include_bytes!("../../assets/icons/lucide/settings.svg"),
    ),
    (
        "shield-check",
        include_bytes!("../../assets/icons/lucide/shield-check.svg"),
    ),
    (
        "square",
        include_bytes!("../../assets/icons/lucide/square.svg"),
    ),
    (
        "trash-2",
        include_bytes!("../../assets/icons/lucide/trash-2.svg"),
    ),
    (
        "unplug",
        include_bytes!("../../assets/icons/lucide/unplug.svg"),
    ),
    ("x", include_bytes!("../../assets/icons/lucide/x.svg")),
];

pub fn load(name: &str) -> Option<&'static [u8]> {
    ICONS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, data)| *data)
}
