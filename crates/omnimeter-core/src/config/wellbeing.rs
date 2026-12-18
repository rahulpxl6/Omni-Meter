use super::limits::{AppLimitRule, LimitAction};
use chrono::{DateTime, Datelike, Local, NaiveDate, Timelike, Weekday};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ProductivityTier {
    FocusWork,
    Collaborative,
    #[default]
    Neutral,
    Leisure,
}

impl ProductivityTier {
    pub fn label(self) -> &'static str {
        match self {
            Self::FocusWork => "Deep Focus",
            Self::Collaborative => "Collaborative",
            Self::Neutral => "Neutral / System",
            Self::Leisure => "Personal & Leisure",
        }
    }
}

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum AppCategory {
    #[serde(alias = "work_dev")]
    CodeDev,
    AiResearch,
    Creative,
    Office,
    Communication,
    Social,
    #[serde(alias = "media")]
    Entertainment,
    Audio,
    Gaming,
    Browsers,
    Utilities,
    #[default]
    Other,
}

impl AppCategory {
    pub const ALL: [Self; 12] = [
        Self::CodeDev,
        Self::AiResearch,
        Self::Creative,
        Self::Office,
        Self::Communication,
        Self::Social,
        Self::Entertainment,
        Self::Audio,
        Self::Gaming,
        Self::Browsers,
        Self::Utilities,
        Self::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::CodeDev => "Code & Dev",
            Self::AiResearch => "AI & Research",
            Self::Creative => "Design & Creative",
            Self::Office => "Docs & Office",
            Self::Communication => "Communication",
            Self::Social => "Social Media",
            Self::Entertainment => "Video & Streaming",
            Self::Audio => "Music & Audio",
            Self::Gaming => "Gaming",
            Self::Browsers => "Web Browsing",
            Self::Utilities => "System & Utilities",
            Self::Other => "Uncategorized",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::CodeDev => "code_dev",
            Self::AiResearch => "ai_research",
            Self::Creative => "creative",
            Self::Office => "office",
            Self::Communication => "communication",
            Self::Social => "social",
            Self::Entertainment => "entertainment",
            Self::Audio => "audio",
            Self::Gaming => "gaming",
            Self::Browsers => "browsers",
            Self::Utilities => "utilities",
            Self::Other => "other",
        }
    }

    pub fn productivity_tier(self) -> ProductivityTier {
        match self {
            Self::CodeDev | Self::AiResearch | Self::Creative | Self::Office => {
                ProductivityTier::FocusWork
            }
            Self::Communication | Self::Browsers => ProductivityTier::Collaborative,
            Self::Utilities | Self::Audio | Self::Other => ProductivityTier::Neutral,
            Self::Social | Self::Entertainment | Self::Gaming => ProductivityTier::Leisure,
        }
    }

    /// Hue in `[0.0, 1.0)` matching OmniMeter's palette accents.
    pub fn hue(self) -> f32 {
        match self {
            Self::CodeDev => 214.0 / 360.0,
            Self::AiResearch => 252.0 / 360.0,
            Self::Creative => 294.0 / 360.0,
            Self::Office => 198.0 / 360.0,
            Self::Communication => 158.0 / 360.0,
            Self::Social => 348.0 / 360.0,
            Self::Entertainment => 326.0 / 360.0,
            Self::Audio => 138.0 / 360.0,
            Self::Gaming => 272.0 / 360.0,
            Self::Browsers => 184.0 / 360.0,
            Self::Utilities => 36.0 / 360.0,
            Self::Other => 220.0 / 360.0,
        }
    }

    pub fn classify(app_key: &str, name: &str) -> Self {
        let exe = app_key
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or(app_key)
            .to_ascii_lowercase();
        let low_name = name.to_ascii_lowercase();
        let path_low = app_key.to_ascii_lowercase();

        if matches!(
            exe.as_str(),
            "chrome.exe"
                | "msedge.exe"
                | "brave.exe"
                | "firefox.exe"
                | "opera.exe"
                | "opera_gx.exe"
                | "vivaldi.exe"
                | "arc.exe"
                | "tor.exe"
                | "zen.exe"
                | "waterfox.exe"
                | "librewolf.exe"
        ) {
            return Self::Browsers;
        }
        if matches!(
            exe.as_str(),
            "code.exe"
                | "cursor.exe"
                | "windsurf.exe"
                | "antigravity.exe"
                | "zed.exe"
                | "devenv.exe"
                | "rider64.exe"
                | "idea64.exe"
                | "clion64.exe"
                | "pycharm64.exe"
                | "rustrover64.exe"
                | "webstorm64.exe"
                | "goland64.exe"
                | "datagrip64.exe"
                | "studio64.exe"
                | "sublime_text.exe"
                | "notepad++.exe"
                | "nvim.exe"
                | "vim.exe"
                | "windowsterminal.exe"
                | "powershell.exe"
                | "pwsh.exe"
                | "cmd.exe"
                | "wezterm-gui.exe"
                | "alacritty.exe"
                | "wt.exe"
                | "kitty.exe"
                | "dbeaver.exe"
                | "postman.exe"
                | "insomnia.exe"
                | "bruno.exe"
                | "docker desktop.exe"
                | "githubdesktop.exe"
                | "fork.exe"
                | "sourcetree.exe"
                | "pgadmin4.exe"
                | "cargo.exe"
                | "rustc.exe"
                | "node.exe"
                | "python.exe"
                | "python3.exe"
                | "go.exe"
                | "git.exe"
                | "gh.exe"
                | "wsl.exe"
                | "ubuntu.exe"
                | "adb.exe"
                | "scrcpy.exe"
                | "gitkraken.exe"
                | "lazygit.exe"
                | "mobaxterm.exe"
                | "termius.exe"
                | "winscp.exe"
                | "filezilla.exe"
                | "wireshark.exe"
                | "fiddler.exe"
        ) || exe.starts_with("language_server")
            || path_low.contains("jetbrains")
            || path_low.contains("microsoft vs code")
            || low_name.contains("visual studio")
            || low_name.contains("android studio")
            || low_name.contains("docker")
        {
            return Self::CodeDev;
        }
        if matches!(
            exe.as_str(),
            "obsidian.exe"
                | "notion.exe"
                | "anytype.exe"
                | "anki.exe"
                | "zotero.exe"
                | "logseq.exe"
                | "ollama.exe"
                | "ollama app.exe"
                | "lmstudio.exe"
                | "lm studio.exe"
                | "claude.exe"
                | "chatgpt.exe"
                | "codex.exe"
                | "perplexity.exe"
        ) || low_name.contains("obsidian")
            || low_name.contains("notion")
            || low_name.contains("anytype")
            || low_name.contains("ollama")
            || low_name.contains("lm studio")
            || path_low.contains("openai.codex")
        {
            return Self::AiResearch;
        }
        if matches!(
            exe.as_str(),
            "figma.exe"
                | "canva.exe"
                | "blender.exe"
                | "unity.exe"
                | "godot.exe"
                | "unrealeditor.exe"
                | "photoshop.exe"
                | "illustrator.exe"
                | "premiere.exe"
                | "adobe premiere pro.exe"
                | "afterfx.exe"
                | "lightroom.exe"
                | "resolve.exe"
                | "krita.exe"
                | "gimp-2.10.exe"
                | "inkscape.exe"
                | "obs64.exe"
                | "obs32.exe"
                | "streamlabs obs.exe"
                | "audacity.exe"
                | "fl64.exe"
                | "capcut.exe"
        ) || path_low.contains(r"\adobe\")
            || low_name.contains("figma")
            || low_name.contains("blender")
            || low_name.contains("obs studio")
            || low_name.contains("davinci resolve")
            || low_name.contains("photoshop")
        {
            return Self::Creative;
        }
        if matches!(
            exe.as_str(),
            "winword.exe"
                | "excel.exe"
                | "powerpnt.exe"
                | "onenote.exe"
                | "msaccess.exe"
                | "mspub.exe"
                | "visio.exe"
                | "soffice.exe"
                | "swriter.exe"
                | "scalc.exe"
                | "acrobat.exe"
                | "acrord32.exe"
                | "sumatrapdf.exe"
                | "foxitpdfreader.exe"
                | "todoist.exe"
                | "linear.exe"
                | "sdxhelper.exe"
                | "officeclicktorun.exe"
                | "officec2rclient.exe"
                | "actionsserver.exe"
        ) || low_name.contains("libreoffice")
            || low_name.contains("acrobat")
            || path_low.contains(r"\microsoft office\")
        {
            return Self::Office;
        }
        if matches!(
            exe.as_str(),
            "discord.exe"
                | "slack.exe"
                | "ms-teams.exe"
                | "teams.exe"
                | "telegram.exe"
                | "whatsapp.root.exe"
                | "whatsapp.exe"
                | "signal.exe"
                | "zoom.exe"
                | "webex.exe"
                | "olk.exe"
                | "outlook.exe"
                | "thunderbird.exe"
                | "skype.exe"
                | "hxmail.exe"
                | "hxcalendarappimm.exe"
                | "nectarlink-desktop.exe"
                | "nectarlink-agent.exe"
                | "phonexperiencehost.exe"
        ) || low_name.contains("whatsapp")
            || low_name.contains("discord")
            || low_name.contains("slack")
            || low_name.contains("telegram")
            || low_name.contains("microsoft teams")
            || low_name.contains("outlook")
            || (low_name.contains("nectarlink")
                && !exe.contains("setup")
                && !exe.contains("uninstall"))
            || low_name.contains("phone link")
        {
            return Self::Communication;
        }
        if matches!(
            exe.as_str(),
            "spotify.exe"
                | "music.ui.exe"
                | "applemusic.exe"
                | "itunes.exe"
                | "musicbee.exe"
                | "foobar2000.exe"
                | "aimp.exe"
                | "fxsound.exe"
                | "tidal.exe"
                | "voicemeeter.exe"
                | "voicemeeter8.exe"
                | "lumosync.exe"
                | "plexamp.exe"
        ) || low_name.contains("spotify")
            || low_name.contains("apple music")
            || low_name.contains("soundcloud")
            || low_name.contains("lumo sync")
            || low_name.contains("music player")
        {
            return Self::Audio;
        }
        if matches!(
            exe.as_str(),
            "vlc.exe"
                | "mpv.exe"
                | "mpc-hc64.exe"
                | "mpc-be64.exe"
                | "potplayermini64.exe"
                | "video.ui.exe"
                | "stremio.exe"
                | "plex.exe"
                | "plex htpc.exe"
                | "netflix.exe"
                | "kodi.exe"
                | "kmplayer64.exe"
                | "kmplayer.exe"
                | "kmploading.exe"
                | "moonlight.exe"
        ) || low_name.contains("media player")
            || low_name.contains("kmplayer")
            || low_name.contains("vlc")
        {
            return Self::Entertainment;
        }
        if matches!(
            exe.as_str(),
            "steam.exe"
                | "steamwebhelper.exe"
                | "epicgameslauncher.exe"
                | "riotclientservices.exe"
                | "valorant.exe"
                | "valorant-win64-shipping.exe"
                | "leagueclient.exe"
                | "minecraft.exe"
                | "xboxpcapp.exe"
                | "battle.net.exe"
                | "eaapp.exe"
                | "eadesktop.exe"
                | "upc.exe"
                | "galaxyclient.exe"
                | "robloxplayerbeta.exe"
                | "genshinimpact.exe"
                | "cs2.exe"
                | "gamingservices.exe"
                | "gamebar.exe"
                | "gameinputrawinputproxy.exe"
        ) || path_low.contains(r"\steamapps\")
            || path_low.contains(r"\epic games\")
            || path_low.contains(r"\riot games\")
            || path_low.contains(r"\xboxgames\")
            || path_low.contains(r"\battle.net\")
        {
            return Self::Gaming;
        }
        if matches!(
            exe.as_str(),
            "explorer.exe"
                | "taskmgr.exe"
                | "systemsettings.exe"
                | "control.exe"
                | "regedit.exe"
                | "omnimeter-studio.exe"
                | "omnimeter.exe"
                | "notepad.exe"
                | "calc.exe"
                | "calculatorapp.exe"
                | "snippingtool.exe"
                | "screenclippinghost.exe"
                | "powertoys.exe"
                | "everything.exe"
                | "7zfm.exe"
                | "winrar.exe"
                | "peazip.exe"
                | "qbittorrent.exe"
                | "utorrent.exe"
                | "idman.exe"
                | "searchhost.exe"
                | "shellexperiencehost.exe"
                | "mmc.exe"
                | "textinputhost.exe"
                | "sechealthui.exe"
                | "shellhost.exe"
                | "startmenuexperiencehost.exe"
                | "lockapp.exe"
                | "hwinfo64.exe"
                | "msi afterburner.exe"
                | "nvidia app.exe"
                | "lenovovantage.exe"
                | "armourycrate.exe"
                | "logioptionsplus.exe"
                | "lghub.exe"
                | "svchost.exe"
                | "msedgewebview2.exe"
                | "speedtest.exe"
                | "omnimeter-service.exe"
                | "system"
                | "speedmeter.exe"
                | "braveupdate.exe"
                | "updater.exe"
                | "googleupdate.exe"
                | "taskhostw.exe"
                | "backgroundtaskhost.exe"
                | "wermgr.exe"
                | "rundll32.exe"
                | "sihclient.exe"
                | "mousocoreworker.exe"
                | "usoclient.exe"
                | "wuauclt.exe"
                | "tiworker.exe"
                | "apphostregistrationverifier.exe"
                | "windowspackagemanagerserver.exe"
                | "softlandingtask.exe"
                | "microsoftstartfeedprovider.exe"
                | "mpdefendercoreservice.exe"
                | "msmpeng.exe"
                | "mpcmdrun.exe"
                | "mspcmanagerservice.exe"
                | "mspcmanagercore.exe"
                | "mspcmanager.exe"
                | "asusverifyjwt.exe"
                | "asussoftwaremanager.exe"
                | "asusmyasus.exe"
                | "asuskeyboardhost.exe"
                | "unigetui.exe"
                | "wingetui.exe"
                | "winget.exe"
                | "wallpaper64.exe"
                | "wallpaper32.exe"
                | "wallpaperui.exe"
                | "web-desktop.exe"
                | "localsend_app.exe"
                | "abdownloadmanager.exe"
                | "abdownloadmanagernativemessaginghost.exe"
                | "misterdownloadmanager.exe"
                | "protonpass.exe"
                | "proton-authenticator.exe"
                | "rtkuwp.exe"
                | "photos.exe"
                | "winstore.app.exe"
                | "widgetboard.exe"
                | "pickerhost.exe"
                | "openwith.exe"
                | "yt-dlp.exe"
                | "prism.exe"
                | "prism-native-host.exe"
                | "twindesk.exe"
                | "flow.launcher.exe"
                | "wiztree.exe"
                | "wiztree64.exe"
                | "treesizefree.exe"
                | "tailscale-ipn.exe"
                | "tailscaled.exe"
                | "wireguard.exe"
                | "sharex.exe"
                | "greenshot.exe"
                | "flameshot.exe"
                | "eartrumpet.exe"
                | "translucenttb.exe"
                | "rainmeter.exe"
                | "rufus.exe"
                | "wixstdba.exe"
        ) || low_name.contains("windows security")
            || low_name.contains("task manager")
            || low_name.contains("powertoys")
            || low_name.contains("nvidia")
            || low_name.contains("unigetui")
            || low_name.contains("wallpaper engine")
            || path_low.contains(r"\web\engine\")
            || exe.ends_with("setup.exe")
            || exe.contains("uninstall")
            || path_low.starts_with(r"c:\windows\")
            || path_low.starts_with("pid:")
        {
            return Self::Utilities;
        }
        Self::Other
    }

    pub fn classify_context(context: &str) -> Self {
        Self::classify_context_for_app(context, "browser.exe", "Browser")
    }

    pub fn classify_context_for_app(context: &str, app_key: &str, app_name: &str) -> Self {
        let host = Self::classify(app_key, app_name);
        // Dedicated desktop apps (IDE, DAW, Media Player, Game) own their workspace/document titles
        // unless this is a general Browser or Communication/Office host.
        if !matches!(host, Self::Browsers | Self::Other) {
            return host;
        }

        let low = context.to_ascii_lowercase();
        let trim_low = low.trim();
        if trim_low == "new tab" || trim_low == "browser settings" || trim_low.is_empty() {
            return Self::Browsers;
        }

        // Order matters: check specific compound brands ("youtube music") before "youtube".
        if low.contains("youtube music")
            || low.contains("music.youtube")
            || low.contains("spotify")
            || low.contains("apple music")
            || low.contains("soundcloud")
            || low.contains("tidal")
            || low.contains("deezer")
            || low.contains("bandcamp")
            || low.contains("audible")
        {
            return Self::Audio;
        }
        if low.contains("youtube")
            || low.contains("netflix")
            || low.contains("prime video")
            || low.contains("primevideo")
            || low.contains("disney+")
            || low.contains("twitch")
            || low.contains("crunchyroll")
            || low.contains("hianime")
            || low.contains("ani.pm")
            || low.contains("aniwave")
            || low.contains("aniwatch")
            || low.contains("animepahe")
            || low.contains("miruro")
            || low.contains("kotoplay")
            || low.contains("re:anime")
            || low.contains("anikai")
            || low.contains("9anime")
            || low.contains("gogoanime")
            || low.contains("sub & dub")
            || low.contains("hotstar")
            || low.contains("jiocinema")
            || low.contains("sonyliv")
            || low.contains("hulu")
            || low.contains("bilibili")
            || low.contains("kick.com")
            || low.contains("vimeo")
            || low.contains("plex")
            || low.contains("stremio")
        {
            return Self::Entertainment;
        }
        if low.contains("github")
            || low.contains("gitlab")
            || low.contains("bitbucket")
            || low.contains("stackoverflow")
            || low.contains("stack overflow")
            || low.contains("localhost")
            || low.contains("127.0.0.1")
            || low.contains("crates.io")
            || low.contains("npmjs")
            || low.contains("pypi.org")
            || low.contains("vercel")
            || low.contains("supabase")
            || low.contains("cloudflare")
            || low.contains("aws")
            || low.contains("azure")
            || low.contains("google cloud")
            || low.contains("firebase")
            || low.contains("netlify")
            || low.contains("railway")
            || low.contains("leetcode")
            || low.contains("codeforces")
            || low.contains("codepen")
            || low.contains("replit")
            || low.contains("codesandbox")
            || low.contains("docker")
        {
            return Self::CodeDev;
        }
        if low.contains("chatgpt")
            || low.contains("openai")
            || low.contains("claude")
            || low.contains("gemini")
            || low.contains("perplexity")
            || low.contains("deepseek")
            || low.contains("grok")
            || low.contains("copilot")
            || low.contains("v0.app")
            || low.contains("v0 by vercel")
            || low.contains("build full-stack web apps")
            || low.contains("lovable")
            || low.contains("bolt.new")
            || low.contains("huggingface")
            || low.contains("hugging face")
            || low.contains("notebooklm")
            || low.contains("poe.com")
            || low.contains("docs.rs")
            || low.contains("mdn")
            || low.contains("arxiv")
            || low.contains("wikipedia")
            || low.contains("readthedocs")
            || low.contains("devdocs")
            || low.contains("w3schools")
            || low.contains("geeksforgeeks")
            || low.contains("hacker news")
            || low.contains("notion")
            || low.contains("obsidian")
        {
            return Self::AiResearch;
        }
        if low.contains("figma")
            || low.contains("canva")
            || low.contains("dribbble")
            || low.contains("behance")
            || low.contains("excalidraw")
            || low.contains("miro")
            || low.contains("photopea")
            || low.contains("framer")
        {
            return Self::Creative;
        }
        if low.contains("google docs")
            || low.contains("google sheets")
            || low.contains("google slides")
            || low.contains("google drive")
            || low.contains("google calendar")
            || low.contains("linear")
            || low.contains("jira")
            || low.contains("atlassian")
            || low.contains("asana")
            || low.contains("trello")
            || low.contains("clickup")
            || low.contains("todoist")
            || low.contains("airtable")
        {
            return Self::Office;
        }
        if low.contains("whatsapp")
            || low.contains("discord")
            || low.contains("slack")
            || low.contains("teams")
            || low.contains("telegram")
            || low.contains("gmail")
            || low.contains("mail.google")
            || low.contains("outlook")
            || low.contains("proton")
            || low.contains("zoom")
            || low.contains("google meet")
            || low.contains("linkedin")
        {
            return Self::Communication;
        }
        if low.contains("x / twitter")
            || trim_low == "x"
            || low.contains("twitter.com")
            || low.contains("x.com")
            || low.contains("reddit")
            || low.contains("instagram")
            || low.contains("facebook")
            || low.contains("threads")
            || low.contains("bluesky")
            || low.contains("tiktok")
            || low.contains("pinterest")
        {
            return Self::Social;
        }
        if low.contains("chess.com")
            || low.contains("lichess")
            || low.contains("itch.io")
            || low.contains("roblox")
            || low.contains("steampowered")
            || low.contains("epic games")
            || low.contains("nexus mods")
            || low.contains("curseforge")
        {
            return Self::Gaming;
        }

        // Tier 3 Semantic Keyword Heuristics for unknown sites/domains
        if low.contains("anime")
            || low.contains("episode")
            || low.contains("stream")
            || low.contains("watch ")
            || low.contains("movies")
            || low.contains("tv series")
        {
            return Self::Entertainment;
        }
        if low.contains("music")
            || low.contains("podcast")
            || low.contains("radio")
            || low.contains("lyrics")
        {
            return Self::Audio;
        }
        if low.contains("docs")
            || low.contains("documentation")
            || low.contains("reference")
            || low.contains("tutorial")
            || low.contains("wiki")
            || low.contains("research")
        {
            return Self::AiResearch;
        }
        if low.contains("api")
            || low.contains("console")
            || low.contains("sdk")
            || low.contains("deploy")
        {
            return Self::CodeDev;
        }
        if low.contains("inbox")
            || low.contains("chat")
            || low.contains("messages")
            || low.contains("mail")
        {
            return Self::Communication;
        }

        if host == Self::Other {
            Self::Browsers
        } else {
            host
        }
    }
}

/// Returns true for OmniMeter's own executables so Screen Time reports can exclude self-observation.
pub fn is_self_app_exe(app_key: &str) -> bool {
    let base = app_key
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(app_key)
        .trim()
        .to_ascii_lowercase();
    matches!(
        base.as_str(),
        "omnimeter-studio.exe" | "omnimeter.exe" | "omnimeter-service.exe"
    )
}

/// Normalizes legacy and noisy browser context labels into canonical site/app names.
pub fn canonical_context_name(raw: &str) -> String {
    let t = raw.trim();
    if t.is_empty() {
        return String::new();
    }
    let low = t.to_ascii_lowercase();
    if low == "x" || low == "home / x" || low == "explore / x" || low == "notifications / x" {
        return "X / Twitter".into();
    }
    if low == "stream sub & dub in hd" || low.contains("kotoplay") {
        return "KotoPlay".into();
    }
    if low.contains("re:anime") {
        return "Re:ANIME".into();
    }
    if low.contains("miruro") {
        return "Miruro".into();
    }
    if low.contains("v0.app")
        || low.contains("build full-stack web apps")
        || low.contains("v0 by vercel")
    {
        return "v0.app".into();
    }
    if matches!(
        low.as_str(),
        "new tab" | "new incognito tab" | "new inprivate tab" | "new private tab" | "start page"
    ) {
        return "New Tab".into();
    }
    if matches!(low.as_str(), "untitled" | "about:blank" | "everything.more") {
        return "Web Page".into();
    }
    t.to_string()
}

/// Returns true for transient Windows shell flyouts / overlays that clutter Screen Time metrics.
pub fn is_system_overlay_exe(app_key: &str) -> bool {
    let base = app_key
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(app_key)
        .trim()
        .to_ascii_lowercase();
    matches!(
        base.as_str(),
        "searchhost.exe"
            | "searchui.exe"
            | "shellhost.exe"
            | "shellexperiencehost.exe"
            | "startmenuexperiencehost.exe"
            | "textinputhost.exe"
            | "lockapp.exe"
            | "credentialuibroker.exe"
            | "credui.exe"
            | "applicationframehost.exe"
            | "sihost.exe"
            | "dwm.exe"
            | "ctfmon.exe"
            | "taskhostw.exe"
            | "dllhost.exe"
            | "conhost.exe"
    ) || base.ends_with(".tmp")
}

/// Maps raw executable paths, PE version metadata, UWP packages, and legacy DB names to clean display names.
fn app_history_identity_impl(
    key: &str,
    file: &str,
    name: &str,
    allow_sync_pe_io: bool,
) -> (String, String) {
    let source = if !key.is_empty() {
        key
    } else if !file.is_empty() {
        file
    } else {
        name
    };
    let exe = source
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(source)
        .to_ascii_lowercase();
    (
        friendly_app_name_impl(key, name, allow_sync_pe_io).to_ascii_lowercase(),
        exe,
    )
}

pub fn app_history_identity(key: &str, file: &str, name: &str) -> (String, String) {
    app_history_identity_impl(key, file, name, true)
}

/// Non-blocking identity helper for GPUI render frames (never performs synchronous PE file I/O).
pub fn app_history_identity_nonblocking(key: &str, file: &str, name: &str) -> (String, String) {
    app_history_identity_impl(key, file, name, false)
}

pub fn friendly_app_name(app_key: &str, fallback_name: &str) -> String {
    friendly_app_name_impl(app_key, fallback_name, true)
}

/// Non-blocking friendly app name resolver for UI render paths.
///
/// Uses the curated table, pre-warmed PE metadata cache, and UWP package names
/// without touching the filesystem or calling `GetFileVersionInfoW` on cache miss.
pub fn friendly_app_name_nonblocking(app_key: &str, fallback_name: &str) -> String {
    friendly_app_name_impl(app_key, fallback_name, false)
}

fn friendly_app_name_impl(app_key: &str, fallback_name: &str, allow_sync_pe_io: bool) -> String {
    let base = app_key.rsplit(['\\', '/']).next().unwrap_or(app_key).trim();
    let base_low = base.to_ascii_lowercase();
    let path_low = app_key.to_ascii_lowercase();
    if base_low == "chrome.exe" && path_low.contains(r"\helium\") {
        return "Helium".to_string();
    }
    let mapped = match base_low.as_str() {
        "brave.exe" => Some("Brave Browser"),
        "chrome.exe" => Some("Google Chrome"),
        "msedge.exe" => Some("Microsoft Edge"),
        "firefox.exe" => Some("Firefox"),
        "opera.exe" => Some("Opera"),
        "opera_gx.exe" => Some("Opera GX"),
        "vivaldi.exe" => Some("Vivaldi"),
        "arc.exe" => Some("Arc"),
        "zen.exe" => Some("Zen Browser"),
        "code.exe" => Some("VS Code"),
        "cursor.exe" => Some("Cursor"),
        "antigravity.exe" => Some("Antigravity"),
        "windsurf.exe" => Some("Windsurf"),
        "zed.exe" => Some("Zed"),
        "devenv.exe" => Some("Visual Studio"),
        "studio64.exe" => Some("Android Studio"),
        "windowsterminal.exe" | "wt.exe" => Some("Windows Terminal"),
        "powershell.exe" | "pwsh.exe" => Some("PowerShell"),
        "cargo.exe" => Some("Cargo"),
        "rustc.exe" => Some("Rust Compiler"),
        "python.exe" | "python3.exe" => Some("Python"),
        "node.exe" => Some("Node.js"),
        "docker desktop.exe" => Some("Docker Desktop"),
        "postman.exe" => Some("Postman"),
        "dbeaver.exe" => Some("DBeaver"),
        "figma.exe" => Some("Figma"),
        "canva.exe" => Some("Canva"),
        "blender.exe" => Some("Blender"),
        "obs64.exe" | "obs32.exe" => Some("OBS Studio"),
        "obsidian.exe" => Some("Obsidian"),
        "notion.exe" => Some("Notion"),
        "ollama.exe" | "ollama app.exe" => Some("Ollama"),
        "lmstudio.exe" | "lm studio.exe" => Some("LM Studio"),
        "claude.exe" => Some("Claude"),
        "chatgpt.exe" => Some("ChatGPT"),
        "codex.exe" => Some("OpenAI Codex"),
        "explorer.exe" => Some("File Explorer"),
        "taskmgr.exe" => Some("Task Manager"),
        "systemsettings.exe" => Some("Windows Settings"),
        "searchhost.exe" => Some("Windows Search"),
        "shellhost.exe" | "shellexperiencehost.exe" => Some("Windows Shell"),
        "startmenuexperiencehost.exe" => Some("Start Menu"),
        "sechealthui.exe" => Some("Windows Security"),
        "snippingtool.exe" => Some("Snipping Tool"),
        "powertoys.exe" => Some("PowerToys"),
        "everything.exe" => Some("Everything"),
        "7zfm.exe" => Some("7-Zip"),
        "winrar.exe" => Some("WinRAR"),
        "qbittorrent.exe" => Some("qBittorrent"),
        "notepad.exe" => Some("Notepad"),
        "notepad++.exe" => Some("Notepad++"),
        "calc.exe" | "calculatorapp.exe" => Some("Calculator"),
        "fxsound.exe" => Some("FxSound"),
        "mmc.exe" => Some("Management Console"),
        "whatsapp.root.exe" | "whatsapp.exe" => Some("WhatsApp"),
        "discord.exe" => Some("Discord"),
        "telegram.exe" => Some("Telegram"),
        "slack.exe" => Some("Slack"),
        "ms-teams.exe" | "teams.exe" => Some("Microsoft Teams"),
        "zoom.exe" => Some("Zoom"),
        "olk.exe" | "outlook.exe" => Some("Outlook"),
        "thunderbird.exe" => Some("Thunderbird"),
        "spotify.exe" => Some("Spotify"),
        "applemusic.exe" | "music.ui.exe" => Some("Apple Music"),
        "vlc.exe" => Some("VLC Media Player"),
        "mpv.exe" => Some("mpv"),
        "mpc-hc64.exe" => Some("MPC-HC"),
        "omnimeter-studio.exe" => Some("OmniMeter Studio"),
        "omnimeter.exe" => Some("OmniMeter Agent"),
        "omnimeter-service.exe" => Some("OmniMeter Telemetry Service"),
        "svchost.exe" => Some("Windows Service Host"),
        "system" => Some("Windows Kernel & System"),
        "msedgewebview2.exe" => Some("Edge WebView2"),
        "speedtest.exe" => Some("Speedtest CLI"),
        "language_server.exe" | "language_server_windows_x64.exe" => Some("Language Server"),
        "winword.exe" => Some("Microsoft Word"),
        "excel.exe" => Some("Microsoft Excel"),
        "powerpnt.exe" => Some("PowerPoint"),
        "onenote.exe" => Some("OneNote"),
        "acrobat.exe" | "acrord32.exe" => Some("Adobe Acrobat"),
        "steam.exe" | "steamwebhelper.exe" => Some("Steam"),
        "epicgameslauncher.exe" => Some("Epic Games"),
        "riotclientservices.exe" => Some("Riot Client"),
        "gamingservices.exe" => Some("Microsoft Gaming Services"),
        "gamebar.exe" => Some("Xbox Game Bar"),
        "gameinputrawinputproxy.exe" => Some("GameInput Service"),
        "braveupdate.exe" => Some("Brave Updater"),
        "updater.exe" | "googleupdate.exe" => Some("Google Updater"),
        "taskhostw.exe" => Some("Windows Task Host"),
        "backgroundtaskhost.exe" => Some("Windows Background Task"),
        "wermgr.exe" => Some("Windows Error Reporting"),
        "rundll32.exe" => Some("Windows Host Process"),
        "sihclient.exe"
        | "mousocoreworker.exe"
        | "usoclient.exe"
        | "wuauclt.exe"
        | "tiworker.exe" => Some("Windows Update"),
        "microsoftstartfeedprovider.exe" => Some("Windows News & Feeds"),
        "windowspackagemanagerserver.exe" => Some("Windows Package Manager"),
        "apphostregistrationverifier.exe" => Some("App Registration Verifier"),
        "softlandingtask.exe" => Some("Windows Experience Helper"),
        "msmpeng.exe" => Some("Microsoft Defender"),
        "mpdefendercoreservice.exe" => Some("Microsoft Defender Core"),
        "mpcmdrun.exe" => Some("Microsoft Defender CLI"),
        "mspcmanagerservice.exe" | "mspcmanagercore.exe" | "mspcmanager.exe" => {
            Some("Microsoft PC Manager")
        }
        "sdxhelper.exe" | "officeclicktorun.exe" | "officec2rclient.exe" | "actionsserver.exe" => {
            Some("Microsoft Office")
        }
        "asusverifyjwt.exe" | "asussoftwaremanager.exe" => Some("ASUS System Service"),
        "asusmyasus.exe" | "asuskeyboardhost.exe" => Some("MyASUS"),
        "unigetui.exe" | "wingetui.exe" => Some("UniGetUI"),
        "winget.exe" => Some("WinGet"),
        "lumosync.exe" => Some("Lumo Sync Music Player"),
        "nectarlink-desktop.exe" | "nectarlink-agent.exe" => Some("NectarLink"),
        "wallpaper64.exe" | "wallpaper32.exe" | "wallpaperui.exe" => Some("Wallpaper Engine"),
        "web-desktop.exe" => Some("W.E.B."),
        "localsend_app.exe" => Some("LocalSend"),
        "abdownloadmanager.exe" => Some("AB Download Manager"),
        "misterdownloadmanager.exe" => Some("Mister Download Manager"),
        "protonpass.exe" => Some("Proton Pass"),
        "proton-authenticator.exe" => Some("Proton Authenticator"),
        "anytype.exe" => Some("Anytype"),
        "twindesk.exe" => Some("TwinDesk"),
        "prism.exe" => Some("Prism"),
        "kmplayer64.exe" | "kmplayer.exe" => Some("KMPlayer"),
        "photos.exe" => Some("Windows Photos"),
        "winstore.app.exe" => Some("Microsoft Store"),
        "rtkuwp.exe" => Some("Realtek Audio Console"),
        "widgetboard.exe" => Some("Windows Widgets"),
        "adb.exe" => Some("Android Debug Bridge"),
        "scrcpy.exe" => Some("scrcpy"),
        "yt-dlp.exe" => Some("yt-dlp"),
        "tailscale-ipn.exe" => Some("Tailscale"),
        "sharex.exe" => Some("ShareX"),
        "eartrumpet.exe" => Some("EarTrumpet"),
        "flow.launcher.exe" => Some("Flow Launcher"),
        "speedmeter.exe" => Some("SpeedMeter"),
        _ if base_low.starts_with("pid:") => Some("Transient System Process"),
        _ => None,
    };
    if let Some(name) = mapped {
        return name.to_string();
    }
    let pe_name = if allow_sync_pe_io {
        crate::sys::pe_friendly_app_name(app_key)
    } else {
        crate::sys::try_cached_pe_friendly_app_name(app_key).flatten()
    };
    if let Some(pe_name) = pe_name {
        return pe_name;
    }
    let fb = fallback_name.trim();
    if !fb.is_empty()
        && !fb.to_ascii_lowercase().ends_with(".exe")
        && !fb.eq_ignore_ascii_case(&base_low)
        && !fb.eq_ignore_ascii_case(base_low.strip_suffix(".exe").unwrap_or(&base_low))
    {
        return fb.to_string();
    }
    let candidate = if !base.is_empty() { base } else { fb };
    crate::sys::humanize_exe_stem(candidate)
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusSessionKind {
    #[default]
    Pomodoro,
    DeepWork,
    Study,
    CustomBreak,
}

impl FocusSessionKind {
    pub const ALL: [Self; 4] = [
        Self::Pomodoro,
        Self::DeepWork,
        Self::Study,
        Self::CustomBreak,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Pomodoro => "Pomodoro",
            Self::DeepWork => "Deep Work",
            Self::Study => "Study",
            Self::CustomBreak => "Break",
        }
    }

    pub fn default_minutes(self) -> u32 {
        match self {
            Self::Pomodoro => 25,
            Self::DeepWork => 50,
            Self::Study => 45,
            Self::CustomBreak => 10,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WellbeingConfig {
    pub enabled: bool,
    pub paused: bool,
    pub track_window_context: bool,
    #[serde(default)]
    pub context_retention_days: Option<u32>,
    pub suppress_private_browsing: bool,
    pub domain_only_browser_tracking: bool,
    pub track_background_states: bool,
    pub ignore_os_shell_overlays: bool,
    pub exclude_self_app: bool,
    pub smart_context_categories: bool,
    pub idle_threshold_secs: u32,
    pub count_media_while_idle: bool,
    pub focus_minutes: u32,
    pub focus_session_kind: FocusSessionKind,
    pub eye_rest_interval_mins: u32,
    pub bedtime_enabled: bool,
    pub bedtime_start_hour: u8,
    pub bedtime_end_hour: u8,
    pub daily_screen_limit_mins: u32,
    pub daily_limit_action: LimitAction,
    pub excluded_apps: Vec<String>,
    pub excluded_domains: Vec<String>,
    pub app_limits: BTreeMap<String, AppLimitRule>,
    pub category_limits: BTreeMap<AppCategory, AppLimitRule>,
    pub category_overrides: BTreeMap<String, AppCategory>,
    pub context_overrides: BTreeMap<String, AppCategory>,
    pub day_rollover_hour: u8,
    pub weekend_schedule_enabled: bool,
    pub weekend_daily_screen_limit_mins: u32,
    pub weekend_bedtime_enabled: bool,
    pub weekend_bedtime_start_hour: u8,
    pub weekend_bedtime_end_hour: u8,
    pub custom_categories: Vec<String>,
    pub custom_app_categories: BTreeMap<String, String>,
    pub custom_context_categories: BTreeMap<String, String>,
}

impl Default for WellbeingConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            paused: false,
            track_window_context: false,
            context_retention_days: Some(30),
            suppress_private_browsing: true,
            domain_only_browser_tracking: false,
            track_background_states: true,
            ignore_os_shell_overlays: true,
            exclude_self_app: true,
            smart_context_categories: true,
            idle_threshold_secs: 120,
            count_media_while_idle: true,
            focus_minutes: 25,
            focus_session_kind: FocusSessionKind::Pomodoro,
            eye_rest_interval_mins: 0,
            bedtime_enabled: false,
            bedtime_start_hour: 23,
            bedtime_end_hour: 7,
            daily_screen_limit_mins: 0,
            daily_limit_action: LimitAction::Notify,
            excluded_apps: Vec::new(),
            excluded_domains: Vec::new(),
            app_limits: BTreeMap::new(),
            category_limits: BTreeMap::new(),
            category_overrides: BTreeMap::new(),
            context_overrides: BTreeMap::new(),
            day_rollover_hour: 0,
            weekend_schedule_enabled: false,
            weekend_daily_screen_limit_mins: 0,
            weekend_bedtime_enabled: false,
            weekend_bedtime_start_hour: 0,
            weekend_bedtime_end_hour: 8,
            custom_categories: Vec::new(),
            custom_app_categories: BTreeMap::new(),
            custom_context_categories: BTreeMap::new(),
        }
    }
}

fn exe_basename_lower(app_key: &str) -> &str {
    app_key.rsplit(['\\', '/']).next().unwrap_or(app_key)
}

impl WellbeingConfig {
    pub fn has_category_override(&self, app_key: &str) -> bool {
        let low = app_key.to_ascii_lowercase();
        if self.category_overrides.contains_key(&low) {
            return true;
        }
        let exe = exe_basename_lower(&low);
        !exe.is_empty() && exe != low && self.category_overrides.contains_key(exe)
    }

    pub fn category_for(&self, app_key: &str, name: &str) -> AppCategory {
        let low = app_key.to_ascii_lowercase();
        if let Some(&cat) = self.category_overrides.get(&low) {
            return cat;
        }
        let exe = exe_basename_lower(&low);
        if !exe.is_empty() {
            if let Some(&cat) = self.category_overrides.get(exe) {
                return cat;
            }
        }
        AppCategory::classify(app_key, name)
    }

    pub fn matching_context_override(&self, context: &str) -> Option<(String, AppCategory)> {
        let k = context.trim().to_ascii_lowercase();
        if k.is_empty() {
            return None;
        }
        if let Some(&cat) = self.context_overrides.get(&k) {
            return Some((k, cat));
        }
        self.context_overrides
            .iter()
            .filter(|(pat, _)| !pat.is_empty() && k.contains(pat.as_str()))
            .max_by_key(|(pat, _)| pat.len())
            .map(|(pat, &cat)| (pat.clone(), cat))
    }

    pub fn is_excluded_app(&self, app_key: &str, app_name: &str) -> bool {
        let low = app_key.trim().to_ascii_lowercase();
        let exe = exe_basename_lower(&low);
        let name_low = app_name.trim().to_ascii_lowercase();
        self.excluded_apps.iter().any(|rule| {
            let r = rule.trim().to_ascii_lowercase();
            !r.is_empty() && (low == r || exe == r || name_low == r || exe.contains(&r))
        })
    }

    pub fn is_excluded_domain_or_context(&self, context: &str) -> bool {
        let low = context.trim().to_ascii_lowercase();
        !low.is_empty()
            && self.excluded_domains.iter().any(|rule| {
                let r = rule.trim().to_ascii_lowercase();
                !r.is_empty() && low.contains(&r)
            })
    }

    pub fn category_for_context(
        &self,
        context: &str,
        app_key: &str,
        app_name: &str,
    ) -> AppCategory {
        if !self.smart_context_categories {
            return self.category_for(app_key, app_name);
        }
        if let Some((_, override_cat)) = self.matching_context_override(context) {
            return override_cat;
        }
        let host = self.category_for(app_key, app_name);
        if self.has_category_override(app_key) {
            return host;
        }
        AppCategory::classify_context_for_app(context, app_key, app_name)
    }

    pub fn app_limit_for(&self, app_key: &str) -> Option<&AppLimitRule> {
        let low = app_key.to_ascii_lowercase();
        self.app_limits
            .get(&low)
            .or_else(|| {
                let exe = exe_basename_lower(&low);
                (!exe.is_empty())
                    .then(|| self.app_limits.get(exe))
                    .flatten()
            })
            .filter(|r| r.daily_mins > 0)
    }

    pub fn category_limit_for(&self, category: AppCategory) -> Option<&AppLimitRule> {
        self.category_limits
            .get(&category)
            .filter(|r| r.daily_mins > 0)
    }

    pub fn logical_date(dt: DateTime<Local>, rollover_hour: u8) -> NaiveDate {
        let r = u32::from(rollover_hour.min(12));
        if dt.hour() < r {
            dt.date_naive()
                .pred_opt()
                .unwrap_or_else(|| dt.date_naive())
        } else {
            dt.date_naive()
        }
    }

    pub fn logical_day_of(&self, dt: DateTime<Local>) -> NaiveDate {
        Self::logical_date(dt, self.day_rollover_hour)
    }

    pub fn logical_day_key(&self, dt: DateTime<Local>) -> String {
        self.logical_day_of(dt).format("%Y-%m-%d").to_string()
    }

    pub fn is_weekend_date(date: NaiveDate) -> bool {
        matches!(date.weekday(), Weekday::Sat | Weekday::Sun)
    }

    pub fn effective_daily_limit_mins(&self, date: NaiveDate) -> u32 {
        if self.weekend_schedule_enabled && Self::is_weekend_date(date) {
            self.weekend_daily_screen_limit_mins
        } else {
            self.daily_screen_limit_mins
        }
    }

    pub fn effective_bedtime(&self, date: NaiveDate) -> (bool, u8, u8) {
        if self.weekend_schedule_enabled && Self::is_weekend_date(date) {
            (
                self.weekend_bedtime_enabled,
                self.weekend_bedtime_start_hour.min(23),
                self.weekend_bedtime_end_hour.min(23),
            )
        } else {
            (
                self.bedtime_enabled,
                self.bedtime_start_hour.min(23),
                self.bedtime_end_hour.min(23),
            )
        }
    }

    pub fn custom_category_for_app(&self, app_key: &str) -> Option<&str> {
        let low = app_key.trim().to_ascii_lowercase();
        if low.is_empty() {
            return None;
        }
        if let Some(label) = self
            .custom_app_categories
            .get(&low)
            .filter(|s| !s.trim().is_empty())
        {
            return Some(label.as_str());
        }
        let exe = exe_basename_lower(&low);
        if !exe.is_empty() {
            if let Some(label) = self
                .custom_app_categories
                .get(exe)
                .filter(|s| !s.trim().is_empty())
            {
                return Some(label.as_str());
            }
        }
        None
    }

    pub fn custom_category_for_context(&self, context: &str) -> Option<(String, String)> {
        let k = context.trim().to_ascii_lowercase();
        if k.is_empty() {
            return None;
        }
        if let Some(label) = self
            .custom_context_categories
            .get(&k)
            .filter(|s| !s.trim().is_empty())
        {
            return Some((k, label.clone()));
        }
        self.custom_context_categories
            .iter()
            .filter(|(pat, label)| {
                !pat.is_empty() && !label.trim().is_empty() && k.contains(pat.as_str())
            })
            .max_by_key(|(pat, _)| pat.len())
            .map(|(pat, label)| (pat.clone(), label.clone()))
    }

    pub fn has_any_app_override(&self, app_key: &str) -> bool {
        self.has_category_override(app_key) || self.custom_category_for_app(app_key).is_some()
    }

    pub fn category_label_for_app(&self, app_key: &str, name: &str) -> String {
        if let Some(custom) = self.custom_category_for_app(app_key) {
            return custom.to_string();
        }
        self.category_for(app_key, name).label().to_string()
    }

    pub fn category_label_for_context(
        &self,
        context: &str,
        app_key: &str,
        app_name: &str,
    ) -> String {
        if self.smart_context_categories {
            if let Some((_, custom_ctx)) = self.custom_category_for_context(context) {
                return custom_ctx;
            }
            if let Some((_, override_cat)) = self.matching_context_override(context) {
                return override_cat.label().to_string();
            }
        }
        if let Some(custom_app) = self.custom_category_for_app(app_key) {
            return custom_app.to_string();
        }
        if self.has_category_override(app_key) {
            return self.category_for(app_key, app_name).label().to_string();
        }
        if self.smart_context_categories {
            AppCategory::classify_context_for_app(context, app_key, app_name)
                .label()
                .to_string()
        } else {
            self.category_for(app_key, app_name).label().to_string()
        }
    }

    pub fn normalize_custom_label(raw: &str) -> Option<String> {
        let trimmed: String = raw.trim().chars().take(32).collect();
        if trimmed.is_empty() {
            return None;
        }
        if AppCategory::ALL
            .iter()
            .any(|cat| cat.label().eq_ignore_ascii_case(&trimmed))
        {
            return None;
        }
        Some(trimmed)
    }

    pub fn add_custom_category(&mut self, raw: &str) -> Option<String> {
        let label = Self::normalize_custom_label(raw)?;
        if let Some(existing) = self
            .custom_categories
            .iter()
            .find(|c| c.eq_ignore_ascii_case(&label))
        {
            return Some(existing.clone());
        }
        self.custom_categories.push(label.clone());
        Some(label)
    }

    pub fn remove_custom_category(&mut self, label: &str) {
        let target = label.trim();
        self.custom_categories
            .retain(|c| !c.eq_ignore_ascii_case(target));
        self.custom_app_categories
            .retain(|_, v| !v.eq_ignore_ascii_case(target));
        self.custom_context_categories
            .retain(|_, v| !v.eq_ignore_ascii_case(target));
    }

    pub fn clear_app_category_override(&mut self, app_key: &str) {
        let low = app_key.trim().to_ascii_lowercase();
        if low.is_empty() {
            return;
        }
        self.category_overrides.remove(&low);
        self.custom_app_categories.remove(&low);
        let exe = exe_basename_lower(&low);
        if !exe.is_empty() && exe != low {
            self.category_overrides.remove(exe);
            self.custom_app_categories.remove(exe);
        }
    }

    pub fn set_app_category_override(&mut self, app_key: &str, cat: AppCategory) {
        let low = app_key.trim().to_ascii_lowercase();
        if low.is_empty() {
            return;
        }
        self.clear_app_category_override(&low);
        self.category_overrides.insert(low, cat);
    }

    pub fn set_app_custom_category(&mut self, app_key: &str, label: &str) -> bool {
        let low = app_key.trim().to_ascii_lowercase();
        let Some(clean) = Self::normalize_custom_label(label) else {
            return false;
        };
        if low.is_empty() {
            return false;
        }
        self.clear_app_category_override(&low);
        self.add_custom_category(&clean);
        self.custom_app_categories.insert(low, clean);
        true
    }
}
