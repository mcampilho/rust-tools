//! The kinds of program, by the name of their executable: what the buttons
//! above the list tick at once.

/// A kind of program. `Other` holds what the table does not know.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Category {
    Browsers,
    Consoles,
    Editors,
    Office,
    Chat,
    Media,
    Games,
    Cloud,
    Other,
    /// Services of Windows (never from the table: by what they are).
    Services,
}

impl Category {
    pub const ALL: [Category; 10] = [
        Category::Browsers,
        Category::Consoles,
        Category::Editors,
        Category::Office,
        Category::Chat,
        Category::Media,
        Category::Games,
        Category::Cloud,
        Category::Other,
        Category::Services,
    ];

    /// The name in the files (settings, what was paused).
    pub fn id(self) -> &'static str {
        match self {
            Category::Browsers => "browsers",
            Category::Consoles => "consoles",
            Category::Editors => "editors",
            Category::Office => "office",
            Category::Chat => "chat",
            Category::Media => "media",
            Category::Games => "games",
            Category::Cloud => "cloud",
            Category::Other => "other",
            Category::Services => "services",
        }
    }

    pub fn from_id(id: &str) -> Option<Category> {
        Category::ALL.into_iter().find(|c| c.id() == id)
    }

    /// The menu label, with its access key (a translation key).
    pub fn label_key(self) -> &'static str {
        match self {
            Category::Browsers => "&Browsers",
            Category::Consoles => "&Consoles",
            Category::Editors => "&Editors and IDEs",
            Category::Office => "&Office and Mail",
            Category::Chat => "C&hat and Calls",
            Category::Media => "&Media and Graphics",
            Category::Games => "&Games",
            Category::Cloud => "Cloud &Sync",
            Category::Other => "O&ther",
            Category::Services => "Ser&vices",
        }
    }

    /// The short name on its button above the list (a translation key).
    pub fn short_key(self) -> &'static str {
        match self {
            Category::Browsers => "Browsers",
            Category::Consoles => "Consoles",
            Category::Editors => "Editors",
            Category::Office => "Office",
            Category::Chat => "Chat",
            Category::Media => "Media",
            Category::Games => "Games",
            Category::Cloud => "Cloud",
            Category::Other => "Other",
            Category::Services => "Services",
        }
    }

    /// The kind of the program `exe` (a file name, with `.exe` or not, any case).
    pub fn of(exe: &str) -> Category {
        let lower = exe.to_lowercase();
        let name = lower.strip_suffix(".exe").unwrap_or(&lower);
        TABLE.iter().find(|(_, names)| names.contains(&name)).map_or(Category::Other, |(c, _)| *c)
    }
}

/// The programs of each kind, as their executables are named on Windows
/// (without `.exe`) and on Linux.
const TABLE: &[(Category, &[&str])] = &[
    (
        Category::Browsers,
        &[
            "chrome",
            "google-chrome",
            "chromium",
            "chromium-browser",
            "msedge",
            "microsoft-edge",
            "firefox",
            "firefox-esr",
            "firefox-bin",
            "brave",
            "brave-browser",
            "vivaldi",
            "vivaldi-bin",
            "opera",
            "librewolf",
            "waterfox",
            "floorp",
            "thorium",
            "zen",
            "palemoon",
            "seamonkey",
            "iexplore",
            "epiphany",
            "falkon",
            "konqueror",
            "midori",
            "qutebrowser",
        ],
    ),
    (
        Category::Consoles,
        &[
            "cmd",
            "powershell",
            "pwsh",
            "windowsterminal",
            "wt",
            "wezterm",
            "wezterm-gui",
            "alacritty",
            "mintty",
            "conemu",
            "conemu64",
            "cmder",
            "hyper",
            "tabby",
            "wsl",
            "bash",
            "zsh",
            "fish",
            "nu",
            "kitty",
            "gnome-terminal",
            "gnome-terminal-server",
            "kgx",
            "ptyxis",
            "konsole",
            "xterm",
            "terminator",
            "tilix",
            "xfce4-terminal",
            "foot",
            "ghostty",
        ],
    ),
    (
        Category::Editors,
        &[
            "code",
            "code - insiders",
            "code-insiders",
            "codium",
            "vscodium",
            "cursor",
            "windsurf",
            "zed",
            "lapce",
            "notepad",
            "notepad++",
            "rpad",
            "sublime_text",
            "subl",
            "atom",
            "vim",
            "gvim",
            "nvim",
            "nvim-qt",
            "neovide",
            "emacs",
            "runemacs",
            "hx",
            "helix",
            "micro",
            "nano",
            "kate",
            "gedit",
            "gnome-text-editor",
            "mousepad",
            "geany",
            "devenv",
            "idea",
            "idea64",
            "pycharm",
            "pycharm64",
            "clion64",
            "rider64",
            "webstorm64",
            "goland64",
            "rustrover64",
            "studio64",
            "fleet",
            "eclipse",
            "godot",
        ],
    ),
    (
        Category::Office,
        &[
            "winword",
            "excel",
            "powerpnt",
            "outlook",
            "olk",
            "onenote",
            "msaccess",
            "mspub",
            "visio",
            "soffice",
            "soffice.bin",
            "libreoffice",
            "swriter",
            "scalc",
            "simpress",
            "wps",
            "et",
            "wpp",
            "acrobat",
            "acrord32",
            "sumatrapdf",
            "foxitpdfreader",
            "okular",
            "evince",
            "rview",
            "thunderbird",
            "obsidian",
            "notion",
            "logseq",
        ],
    ),
    (
        Category::Chat,
        &["teams", "ms-teams", "slack", "discord", "telegram", "whatsapp", "signal", "zoom", "skype", "element", "viber", "mattermost"],
    ),
    (
        Category::Media,
        &[
            "spotify",
            "vlc",
            "mpv",
            "mpc-hc",
            "mpc-hc64",
            "mpc-be64",
            "potplayermini64",
            "wmplayer",
            "itunes",
            "foobar2000",
            "audacious",
            "rhythmbox",
            "totem",
            "obs",
            "obs64",
            "audacity",
            "gimp",
            "gimp-2.10",
            "gimp-3",
            "krita",
            "inkscape",
            "blender",
            "photoshop",
            "illustrator",
            "afterfx",
            "resolve",
            "handbrake",
            "kdenlive",
            "shotcut",
            "paintdotnet",
            "mspaint",
            "i_view64",
            "xnview",
        ],
    ),
    (
        Category::Games,
        &[
            "steam",
            "steamwebhelper",
            "epicgameslauncher",
            "galaxyclient",
            "battle.net",
            "origin",
            "eadesktop",
            "upc",
            "ubisoftconnect",
            "riotclientservices",
            "leagueclient",
            "playnite.desktopapp",
            "heroic",
            "lutris",
            "minecraftlauncher",
        ],
    ),
    (
        Category::Cloud,
        &[
            "onedrive",
            "dropbox",
            "googledrivefs",
            "megasync",
            "nextcloud",
            "owncloud",
            "syncthing",
            "icloudservices",
            "icloud",
            "pcloud",
            "insync",
            "rslsync",
        ],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_by_kind() {
        assert_eq!(Category::of("chrome.exe"), Category::Browsers);
        assert_eq!(Category::of("MSEdge.EXE"), Category::Browsers);
        assert_eq!(Category::of("firefox"), Category::Browsers);
        assert_eq!(Category::of("WindowsTerminal.exe"), Category::Consoles);
        assert_eq!(Category::of("pwsh.exe"), Category::Consoles);
        assert_eq!(Category::of("Code.exe"), Category::Editors);
        assert_eq!(Category::of("Code - Insiders.exe"), Category::Editors);
        assert_eq!(Category::of("WINWORD.EXE"), Category::Office);
        assert_eq!(Category::of("soffice.bin"), Category::Office);
        assert_eq!(Category::of("Discord.exe"), Category::Chat);
        assert_eq!(Category::of("Spotify.exe"), Category::Media);
        assert_eq!(Category::of("steam.exe"), Category::Games);
        assert_eq!(Category::of("OneDrive.exe"), Category::Cloud);
        assert_eq!(Category::of("my-tool.exe"), Category::Other);
        assert_eq!(Category::of(""), Category::Other);
    }

    #[test]
    fn each_name_once_and_ids_back() {
        let mut seen = std::collections::HashSet::new();
        for (_, names) in TABLE {
            for n in *names {
                assert!(seen.insert(*n), "{n} twice");
                assert_eq!(*n, n.to_lowercase());
            }
        }
        for c in Category::ALL {
            assert_eq!(Category::from_id(c.id()), Some(c));
        }
    }
}
