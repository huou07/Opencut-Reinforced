//! The tools OR can use without owning, and how it decides they are usable.
//!
//! An external tool is a separate program: a companion editor, a renderer, a
//! converter. OR never links it and never ships it inside the editor binary.
//! This module is the shared catalog and the probe policy; the caller supplies
//! the command runner, so the same decision runs in a unit test, the app, the
//! CLI and an agent tool.
//!
//! Two rules are encoded here rather than in a screen:
//!
//! * A tool is `Ready` only after its own executable answered. A file on disk
//!   is not a working tool.
//! * Nothing installs, downloads or opens a page on its own. The catalog only
//!   carries the exact command and the official page a person can choose.

use serde::{Deserialize, Serialize};

/// Where a tool can run.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    MacOs,
    Windows,
    Linux,
}

impl Platform {
    /// The platform this build runs on, read from the shared `or_platform`
    /// adapter identity (the composition root installs it; a direct crate test
    /// sees the portable fallback's std identity).
    pub fn current() -> Self {
        match or_platform::host().identity().os {
            or_platform::OsFamily::MacOs => Self::MacOs,
            or_platform::OsFamily::Windows => Self::Windows,
            or_platform::OsFamily::Linux
            | or_platform::OsFamily::Android
            | or_platform::OsFamily::Other => Self::Linux,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::MacOs => "macOS",
            Self::Windows => "Windows",
            Self::Linux => "Linux",
        }
    }
}

/// What a person is trying to make with the tool.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolCategory {
    Composition,
    Animation,
    Vector,
    ThreeD,
    Audio,
    Media,
    Runtime,
}

impl ToolCategory {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Composition => "Video composition",
            Self::Animation => "Animation",
            Self::Vector => "Vector and type",
            Self::ThreeD => "3D",
            Self::Audio => "Audio",
            Self::Media => "Media",
            Self::Runtime => "Runtime",
        }
    }
}

/// A file kind a tool can hand back to OR.
///
/// The list is ordered from most editable to least: a scene or a vector source
/// stays a source, a rendered video is only a rendered video.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputKind {
    MotionScene,
    Svg,
    Lottie,
    Gltf,
    Rive,
    ImageSequence,
    Subtitle,
    Audio,
    Image,
    Video,
    ProjectManifest,
}

impl OutputKind {
    /// True when the output keeps structure OR can edit as separate objects.
    ///
    /// A flat video is deliberately not editable: it is inserted as media and
    /// its source project is kept beside it.
    pub const fn is_structured(self) -> bool {
        matches!(
            self,
            Self::MotionScene
                | Self::Svg
                | Self::Lottie
                | Self::Gltf
                | Self::Rive
                | Self::ImageSequence
                | Self::Subtitle
                | Self::ProjectManifest
        )
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::MotionScene => "MotionScene",
            Self::Svg => "SVG",
            Self::Lottie => "Lottie",
            Self::Gltf => "glTF",
            Self::Rive => "Rive",
            Self::ImageSequence => "image sequence",
            Self::Subtitle => "subtitle",
            Self::Audio => "audio",
            Self::Image => "image",
            Self::Video => "video",
            Self::ProjectManifest => "source project",
        }
    }
}

/// One program to run: the executable plus fixed arguments.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CommandSpec {
    pub program: &'static str,
    pub args: &'static [&'static str],
}

impl CommandSpec {
    pub const fn new(program: &'static str, args: &'static [&'static str]) -> Self {
        Self { program, args }
    }

    /// The command as a person would type it, for copy-to-clipboard.
    pub fn display(self) -> String {
        let mut text = String::from(self.program);
        for argument in self.args {
            text.push(' ');
            if !argument.chars().all(|character| {
                character.is_ascii_alphanumeric()
                    || matches!(character, '-' | '_' | '.' | '/' | ':' | '=')
            }) {
                text.push('\'');
                text.push_str(&argument.replace('\'', "'\\''"));
                text.push('\'');
            } else {
                text.push_str(argument);
            }
        }
        text
    }
}

/// The file a job cannot start without, and the picker that asks for it.
///
/// A renderer needs the animation it should render. The panel asks for the file
/// with the person's own file dialog, so the job never makes anyone type a path
/// and never guesses one.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct JobInput {
    /// What the person is being asked for, in the row's own words.
    pub label: &'static str,
    /// Extensions the dialog offers, without the dot. Empty means any file.
    pub extensions: &'static [&'static str],
}

/// The script OR writes into the companion folder before a job runs through
/// `node`.
///
/// The renderers are ordinary Node scripts that resolve their packages from
/// `OR_COMPANION_DIR`; embedding them here means the app that installs the
/// packages can also hand over the script that uses them, on every platform and
/// without a packaging step.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ToolScript {
    /// Name the script is written under, inside the companion folder.
    pub file: &'static str,
    pub contents: &'static str,
}

/// The Lottie renderer the app hands to a companion folder it installed into.
///
/// `scripts/lottie-render/render.js` is the same file the repository tests use;
/// embedding it keeps the app and the tests on one implementation instead of a
/// copy that drifts.
pub const LOTTIE_RENDER_SCRIPT: &str = include_str!("../../../scripts/lottie-render/render.js");

/// The glTF renderer, embedded for the same reason: the app and the fixture
/// scripts run one implementation. It writes `frame-0000.png` … into the folder
/// it is given, which is why its job names a folder and stitches.
pub const GLTF_RENDER_SCRIPT: &str = include_str!("../../../scripts/gltf-render/render.js");

/// The HTML renderer, embedded for the same reason: the app and the fixture scripts
/// run one implementation. It is the HTML/CSS/JS adapter the code-to-video row names —
/// a sidecar, because a browser is a JavaScript runtime AND a second renderer, and
/// this project refuses both inside the product.
pub const HTML_RENDER_SCRIPT: &str = include_str!("../../../scripts/html-render/render.js");

/// The Manim renderer, embedded for the same reason as the others: the app and the fixture
/// scripts run one implementation.
///
/// Manim is a scene ENGINE with its own CLI, and this script exists for the one thing that
/// CLI will not do: name its output FILE. Manim derives a media directory from the scene
/// name, so a caller cannot say where the result goes; the script runs Manim's own command
/// and moves the result to the path OR asked for. Nothing is re-implemented — a scene is
/// written in Manim's language and drawn by Manim's renderer.
pub const MANIM_RENDER_SCRIPT: &str = include_str!("../../../scripts/manim-render/render.py");

/// The Blender renderer, embedded for the same reason as the others.
///
/// Blender is an APPLICATION with its own scene language and its own Python, and this
/// script exists because neither of those is a problem: `blender --background --python`
/// renders a scene headlessly, and the one thing a companion job must be able to say —
/// where the frames go — is a property the script sets on the scene. Nothing is
/// re-implemented; the geometry, camera and animation are the author's.
pub const BLENDER_RENDER_SCRIPT: &str = include_str!("../../../scripts/blender-render/render.py");

/// The build script for the Rive companion.
///
/// Not a runtime script: the Rive helper is a compiled binary, because the official
/// runtime is C++ (ADR 0025). The project ships the recipe that turns a pinned
/// `rive-runtime` checkout into `rive-render`, so the install step is a script OR
/// owns rather than a sequence of commands a person has to reconstruct.
pub const RIVE_BUILD_SCRIPT: &str =
    include_str!("../../../scripts/rive-render/build_rive_companion.sh");

/// The sources the Rive build recipe compiles.
///
/// Shipped as text for the same reason the recipe is: the setup step must be able to
/// run from the app without a repository checkout, and a build recipe plus its three
/// source files is the whole input.
pub const RIVE_BUILD_SOURCES: &[ToolScript] = &[
    ToolScript {
        file: "main.cpp",
        contents: include_str!("../../../scripts/rive-render/main.cpp"),
    },
    ToolScript {
        file: "surface.hpp",
        contents: include_str!("../../../scripts/rive-render/surface.hpp"),
    },
    ToolScript {
        file: "surface.cpp",
        contents: include_str!("../../../scripts/rive-render/surface.cpp"),
    },
    ToolScript {
        file: "surface_gl.cpp",
        contents: include_str!("../../../scripts/rive-render/surface_gl.cpp"),
    },
    ToolScript {
        file: "surface_metal.mm",
        contents: include_str!("../../../scripts/rive-render/surface_metal.mm"),
    },
    ToolScript {
        file: "egl_context.hpp",
        contents: include_str!("../../../scripts/rive-render/egl_context.hpp"),
    },
    ToolScript {
        file: "png_writer.hpp",
        contents: include_str!("../../../scripts/rive-render/png_writer.hpp"),
    },
];

/// A job a person can start from the panel and stop again.
///
/// The catalog states the program and every fixed argument; the caller appends
/// the one argument that changes per run — where the job writes — so a button
/// never has to build a shell string. `label` is the button's own text: it says
/// what the job makes, not how it works.
///
/// Arguments may hold four tokens, replaced at start: `{input}` is the file the
/// person picked, `{output}` the file the job will write (or the folder it
/// fills, when [`JobOutput::Folder`]), `{script}` the path of a staged
/// [`ToolScript`], and `{frames}` the folder `{output}` stood for — the only
/// token a `stitch` command can use to find what the first command produced.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ToolJob {
    pub program: &'static str,
    pub args: &'static [&'static str],
    pub label: &'static str,
    /// The extension of the file the job writes, so the caller can name it.
    pub extension: &'static str,
    /// Roughly how long the job runs, for the panel's progress line. A hint,
    /// never a limit: the job is stopped by the person, not by this number.
    pub seconds_hint: u64,
    /// Set when the job cannot run without one file from the person.
    pub input: Option<JobInput>,
    /// Set when the job runs a script OR wrote into the companion folder.
    pub script: Option<ToolScript>,
    /// Files the script above compiles or imports, when it is a BUILD recipe.
    ///
    /// A `render.js` is one self-contained file. A recipe that drives a C++ compiler
    /// is not: it names `main.cpp` and the headers beside it, and a setup step that
    /// staged only the recipe would hand `clang++` a file that does not exist. Empty
    /// for every script that needs nothing but itself.
    pub sources: &'static [ToolScript],
    /// Whether `{output}` names a file or a folder the job fills.
    pub output: JobOutput,
    /// A second command that turns what the first one produced into
    /// `{output}`. The glTF renderer writes a frame sequence, not a video, so
    /// its job is two commands with `{frames}` handed from the first to the
    /// second; a job that writes one file leaves this unset.
    pub stitch: Option<CommandSpec>,
}

/// What the `{output}` token means for a job.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum JobOutput {
    /// The job writes this one file.
    #[default]
    File,
    /// The job fills this folder; a `stitch` command reads `{frames}` from it.
    Folder,
}

/// How to get the tool on one platform, in the platform's own package manager.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InstallCommand {
    pub platform: Platform,
    pub command: &'static str,
    /// Shown when the command needs a terminal the app will not open for you.
    pub note: &'static str,
}

/// Everything the manager shows about one tool.
///
/// `summary` answers "what do I make with it"; `benefit` answers "why is this
/// worth installing"; `license` and `size_hint` answer "what am I agreeing to".
#[derive(Clone, Debug)]
pub struct ToolDescriptor {
    pub id: &'static str,
    pub name: &'static str,
    pub category: ToolCategory,
    pub summary: &'static str,
    pub benefit: &'static str,
    pub license: &'static str,
    /// A licence fact that changes whether a person may use it commercially.
    pub license_note: Option<&'static str>,
    pub homepage: &'static str,
    pub install_page: &'static str,
    pub install_commands: &'static [InstallCommand],
    pub size_hint: &'static str,
    pub runtime: &'static str,
    /// The companion GUI executable, when the tool has one.
    pub gui_program: Option<&'static str>,
    /// The probe command: running it must print a version on success.
    pub probe: CommandSpec,
    /// The words a helper's version answer must carry for this build to use it.
    ///
    /// A compiled companion is installed once and outlives the OR that built it. A probe
    /// that only asks `--version` therefore calls an OLD helper "ready" — it answers the
    /// version — and the panel then fails at the first question the new build asks
    /// (`--describe` was exactly that: an installed helper answered `--version` and
    /// replied "not enough arguments" to everything else).
    ///
    /// Empty for a package-managed tool, whose version is read from its manifest.
    pub requires_capabilities: &'static [&'static str],
    /// A command that describes the file a job would render, when the tool can answer.
    ///
    /// Some formats hold more than one thing to draw: a `.riv` may carry several
    /// artboards and, on each, both an animation and a state machine. A job that
    /// renders "the default" therefore renders one of several answers without saying
    /// which. Where the program can be asked, the catalog names the question, and the
    /// setup step becomes a choice rather than a guess.
    pub describe: Option<CommandSpec>,
    /// The tool's own command line, so a run never borrows the probe's flags.
    ///
    /// `probe` answers "is this installed"; `run` is what a person would type
    /// to use it. They differ for a tool reached through a launcher: the Lottie
    /// renderer's probe is `npx --no-install puppeteer-lottie --version`, while
    /// a render is the same launcher without the version flag.
    pub run: Option<CommandSpec>,
    /// The npm package name, for a tool that lives in OR's own folder.
    ///
    /// A folder install is a fact on disk, not a command on `PATH`: reading the
    /// package's own manifest answers "is it installed, and which version"
    /// without depending on the package shipping a `--version` flag.
    pub package: Option<&'static str>,
    /// A job the panel can start and stop, when the tool has one that needs no
    /// input file.
    pub job: Option<ToolJob>,
    pub outputs: &'static [OutputKind],
    /// True when the tool is installed per project rather than per machine.
    pub project_scoped: bool,
    pub removable: bool,
    pub platforms: &'static [Platform],
    /// How to take it off this machine, in plain words.
    pub remove_hint: &'static str,
    /// How to get a newer release, in plain words.
    pub update_hint: &'static str,
}

impl ToolDescriptor {
    pub fn supports(&self, platform: Platform) -> bool {
        self.platforms.contains(&platform)
    }

    pub fn install_command(&self, platform: Platform) -> Option<InstallCommand> {
        self.install_commands
            .iter()
            .copied()
            .find(|command| command.platform == platform)
    }
}

const ALL: &[Platform] = &[Platform::MacOs, Platform::Windows, Platform::Linux];

/// The curated catalog. Order is the order the manager shows.
///
/// This is not every tool OR has ever considered; it is the set whose job,
/// licence and output OR can explain and hand back to a timeline. Libraries
/// that are evaluated but not launched live in the technology review.
pub const TOOLS: &[ToolDescriptor] = &[
    ToolDescriptor {
        id: "ffmpeg",
        name: "FFmpeg",
        category: ToolCategory::Media,
        summary: "Convert, probe and encode the media a project already holds.",
        benefit: "The same build OR ships is available to a person for a one-off conversion, and OR can reuse it for imports and exports.",
        license: "LGPL-2.1-or-later (build-dependent; GPL parts in some builds)",
        license_note: None,
        homepage: "https://ffmpeg.org",
        install_page: "https://ffmpeg.org/download.html",
        install_commands: &[
            InstallCommand {
                platform: Platform::MacOs,
                command: "brew install ffmpeg",
                note: "Homebrew must already be installed.",
            },
            InstallCommand {
                platform: Platform::Windows,
                command: "winget install Gyan.FFmpeg",
                note: "Run in PowerShell.",
            },
            InstallCommand {
                platform: Platform::Linux,
                command: "sudo apt install ffmpeg",
                note: "Debian and Ubuntu.",
            },
        ],
        size_hint: "about 80 MB with codecs",
        runtime: "Native executable; no runtime to install",
        gui_program: None,
        requires_capabilities: &[],
        describe: None,
        probe: CommandSpec::new("ffmpeg", &["-version"]),
        run: Some(CommandSpec::new("ffmpeg", &[])),
        package: None,
        job: Some(ToolJob {
            program: "ffmpeg",
            // A file the person picks, encoded with parts every supported
            // build carries. The previous preset synthesised a test pattern
            // with `-f lavfi`, which the build OR links does not have
            // (`scripts/ffmpeg_configure_args.py`: --disable-everything with an
            // explicit whitelist, --disable-avdevice, --disable-avfilter), so on
            // Windows the panel offered a start button whose run died in a
            // second with "Unknown input format: 'lavfi'". This preset uses the
            // whitelisted h264/aac decoders and the libvpx_vp9/libopus encoders
            // the WebM export already relies on.
            //
            // VP9 at its slowest setting, because the run has to outlive the
            // instant it takes the panel to draw the Stop button: a lossless
            // FFV1 copy of OR's six-second 720p fixture finished in 0.2 s on
            // this machine, while the same clip at -deadline best -cpu-used 0
            // took 22.5 s. The label says it is the slow one, so nobody is
            // surprised by that cost.
            args: &[
                "-y",
                "-hide_banner",
                "-i",
                "{input}",
                "-c:v",
                "libvpx-vp9",
                "-crf",
                "32",
                "-b:v",
                "0",
                "-deadline",
                "best",
                "-cpu-used",
                "0",
                "-c:a",
                "libopus",
                "-b:a",
                "96k",
                "{output}",
            ],
            sources: &[],
            label: "Compress a clip you pick to the smallest WebM (slow)",
            extension: "webm",
            seconds_hint: 90,
            input: Some(JobInput {
                label: "Video",
                extensions: &["mp4", "mov", "m4v", "mkv", "webm"],
            }),
            script: None,
            output: JobOutput::File,
            stitch: None,
        }),
        outputs: &[
            OutputKind::Video,
            OutputKind::Audio,
            OutputKind::Image,
            OutputKind::ImageSequence,
        ],
        project_scoped: false,
        removable: false,
        platforms: ALL,
        remove_hint: "Bundled with OR; remove it with the app, or uninstall the system copy the same way you installed it.",
        update_hint: "Update the system copy with the same package manager (brew upgrade ffmpeg, winget upgrade, or sudo apt upgrade ffmpeg).",
    },
    ToolDescriptor {
        id: "node",
        name: "Node.js",
        category: ToolCategory::Runtime,
        summary: "Runs the script-based companions: SVGO, Remotion and Motion Canvas.",
        benefit: "One runtime unlocks the JavaScript motion and vector tools; OR does not bundle a second copy.",
        license: "MIT",
        license_note: None,
        homepage: "https://nodejs.org",
        install_page: "https://nodejs.org/en/download",
        install_commands: &[
            InstallCommand {
                platform: Platform::MacOs,
                command: "brew install node",
                note: "Homebrew must already be installed.",
            },
            InstallCommand {
                platform: Platform::Windows,
                command: "winget install OpenJS.NodeJS.LTS",
                note: "Run in PowerShell.",
            },
            InstallCommand {
                platform: Platform::Linux,
                command: "sudo apt install nodejs npm",
                note: "Debian and Ubuntu; a newer release is available from nodejs.org.",
            },
        ],
        size_hint: "about 90 MB",
        runtime: "Native executable; npm is bundled",
        gui_program: None,
        requires_capabilities: &[],
        describe: None,
        probe: CommandSpec::new("node", &["--version"]),
        run: Some(CommandSpec::new("node", &[])),
        package: None,
        job: None,
        outputs: &[],
        project_scoped: false,
        removable: true,
        platforms: ALL,
        remove_hint: "brew uninstall node, winget uninstall OpenJS.NodeJS.LTS, or sudo apt remove nodejs npm.",
        update_hint: "brew upgrade node, winget upgrade OpenJS.NodeJS.LTS, or sudo apt upgrade nodejs.",
    },
    ToolDescriptor {
        id: "lottie",
        name: "Lottie renderer",
        category: ToolCategory::Animation,
        summary: "Draw a Lottie animation with a browser and save it as a video or an image sequence.",
        benefit: "An After Effects animation renders without OR carrying a Lottie runtime: the animation file stays the source, and the render lands as a clip with that file recorded beside it.",
        license: "MIT (puppeteer-lottie, lottie-web)",
        license_note: Some(
            "Runs the animation in a browser OR starts; OR bundles neither the renderer nor a Chromium download.",
        ),
        homepage: "https://github.com/transitive-bullshit/puppeteer-lottie",
        install_page: "https://github.com/transitive-bullshit/puppeteer-lottie#readme",
        install_commands: &[
            InstallCommand {
                platform: Platform::MacOs,
                command: "npm install puppeteer-lottie",
                note: "Per project, not per machine; needs Node.js and a browser.",
            },
            InstallCommand {
                platform: Platform::Windows,
                command: "npm install puppeteer-lottie",
                note: "Per project, not per machine; needs Node.js and a browser.",
            },
            InstallCommand {
                platform: Platform::Linux,
                command: "npm install puppeteer-lottie",
                note: "Per project, not per machine; needs Node.js and a browser.",
            },
        ],
        size_hint: "about 300 MB with the browser download",
        runtime: "Node.js and a Chromium browser",
        gui_program: None,
        requires_capabilities: &[],
        describe: None,
        probe: CommandSpec::new("npx", &["--no-install", "puppeteer-lottie", "--version"]),
        run: Some(CommandSpec::new("node", &[])),
        package: Some("puppeteer-lottie"),
        // The renderer is a script OR writes into the folder it installed the
        // packages into; `node` runs it with the animation the person picked and
        // the file the panel names. `OR_COMPANION_DIR` is what lets the script
        // find `puppeteer-lottie` there rather than on PATH.
        job: Some(ToolJob {
            program: "node",
            args: &["{script}", "{input}", "{output}"],
            label: "Render a Lottie animation to MP4",
            extension: "mp4",
            seconds_hint: 20,
            input: Some(JobInput {
                label: "Lottie animation",
                extensions: &["json"],
            }),
            sources: &[],
            script: Some(ToolScript {
                file: "render.js",
                contents: LOTTIE_RENDER_SCRIPT,
            }),
            output: JobOutput::File,
            stitch: None,
        }),
        outputs: &[
            OutputKind::Lottie,
            OutputKind::Video,
            OutputKind::ImageSequence,
        ],
        project_scoped: true,
        removable: true,
        platforms: ALL,
        remove_hint: "Delete the renderer folder; it is installed per project and OR stores nothing else.",
        update_hint: "Run npm update inside the renderer folder.",
    },
    ToolDescriptor {
        id: "gltf",
        name: "glTF renderer",
        category: ToolCategory::ThreeD,
        summary: "Draw a glTF or GLB model with a browser and save it as a video or an image sequence.",
        benefit: "A model exported from Blender or another 3D tool becomes a clip without OR carrying a glTF engine: the model file stays the source and is recorded beside the render.",
        license: "MIT (three.js)",
        license_note: Some(
            "Runs the model in a browser OR starts; OR bundles neither three.js nor a Chromium download.",
        ),
        homepage: "https://threejs.org",
        install_page: "https://threejs.org/docs/#examples/en/loaders/GLTFLoader",
        install_commands: &[
            InstallCommand {
                platform: Platform::MacOs,
                command: "npm install three@0.137.0 puppeteer@13.7.0",
                note: "Installs the renderer's own dependency, three.js, and the browser driver it renders through.",
            },
            InstallCommand {
                platform: Platform::Windows,
                command: "npm install three@0.137.0 puppeteer@13.7.0",
                note: "Installs the renderer's own dependency, three.js, and the browser driver it renders through.",
            },
            InstallCommand {
                platform: Platform::Linux,
                command: "npm install three@0.137.0 puppeteer@13.7.0",
                note: "Installs the renderer's own dependency, three.js, and the browser driver it renders through.",
            },
        ],
        size_hint: "about 300 MB with the browser download",
        runtime: "Node.js and a Chromium browser",
        gui_program: None,
        requires_capabilities: &[],
        describe: None,
        probe: CommandSpec::new("npx", &["--no-install", "three", "--version"]),
        // `three` has no command line of its own; a glTF render goes through a
        // script the project owns, so there is nothing OR may launch directly.
        run: None,
        package: Some("three"),
        // The model becomes frames; ffmpeg turns those frames into one file.
        // Splitting it this way keeps the renderer honest — it really writes
        // `frame-0000.png` … — and gives the panel one file to name, which is
        // what a job promises. 90 frames at 30 fps is three seconds of motion
        // at the angle the script picks, the same length the Lottie job takes.
        job: Some(ToolJob {
            program: "node",
            args: &["{script}", "{input}", "{frames}", "90", "1280", "720"],
            label: "Render a glTF model to a WebM clip",
            extension: "webm",
            seconds_hint: 40,
            input: Some(JobInput {
                label: "glTF model",
                extensions: &["gltf", "glb"],
            }),
            sources: &[],
            script: Some(ToolScript {
                file: "render.js",
                contents: GLTF_RENDER_SCRIPT,
            }),
            output: JobOutput::Folder,
            // VP9 rather than H.264: the H.264 encoders in OR's FFmpeg are the
            // platforms' hardware ones, and image2 -> libvpx-vp9 uses only parts
            // every supported build carries (`scripts/ffmpeg_configure_args.py`
            // whitelists libvpx_vp9, the image2 demuxer and the webm muxer).
            stitch: Some(CommandSpec::new(
                "ffmpeg",
                &[
                    "-y",
                    "-hide_banner",
                    "-framerate",
                    "30",
                    "-i",
                    "{frames}/frame-%04d.png",
                    "-c:v",
                    "libvpx-vp9",
                    "-crf",
                    "32",
                    "-b:v",
                    "0",
                    "-row-mt",
                    "1",
                    "-pix_fmt",
                    "yuv420p",
                    "{output}",
                ],
            )),
        }),
        outputs: &[
            OutputKind::Gltf,
            OutputKind::Video,
            OutputKind::ImageSequence,
        ],
        project_scoped: true,
        removable: true,
        platforms: ALL,
        remove_hint: "Delete the renderer folder; it is installed per project and OR stores nothing else.",
        update_hint: "Run npm update inside the renderer folder.",
    },
    ToolDescriptor {
        id: "html",
        name: "HTML renderer",
        category: ToolCategory::Animation,
        summary: "Draw an HTML page — its CSS, its canvas and its own JavaScript — with a browser and save it as a video or an image sequence.",
        benefit: "A title card, a lower third or a whole animated scene written as a web page becomes a clip, and the page stays the source: OR runs no JavaScript and carries no browser, and the file that produced the render is recorded beside it.",
        license: "MIT (puppeteer)",
        license_note: Some(
            "Runs the page in a browser OR starts; OR bundles neither Chromium nor a JavaScript runtime of its own.",
        ),
        homepage: "https://pptr.dev",
        install_page: "https://pptr.dev/guides/getting-started",
        install_commands: &[
            InstallCommand {
                platform: Platform::MacOs,
                command: "npm install puppeteer@13.7.0",
                note: "Per project, not per machine; Downloads a Chromium build the renderer drives.",
            },
            InstallCommand {
                platform: Platform::Windows,
                command: "npm install puppeteer@13.7.0",
                note: "Per project, not per machine; downloads a Chromium build the renderer drives.",
            },
            InstallCommand {
                platform: Platform::Linux,
                command: "npm install puppeteer@13.7.0",
                note: "Per project, not per machine; downloads a Chromium build the renderer drives.",
            },
        ],
        size_hint: "about 300 MB with the browser download",
        runtime: "Node.js and a Chromium browser",
        gui_program: None,
        requires_capabilities: &[],
        describe: None,
        probe: CommandSpec::new("npx", &["--no-install", "puppeteer", "--version"]),
        // Puppeteer has no command line of its own, so there is nothing OR may launch
        // directly: every render goes through the script the project owns.
        run: None,
        package: Some("puppeteer"),
        // Frames rather than a file, stitched by FFmpeg, for the reason the glTF job
        // documents: the renderer really does write `frame-0000.png` …, which is what
        // an image sequence output claims, and the stitch gives the panel one file to
        // name. 90 frames at 30 fps is three seconds, the same length every companion
        // job takes.
        job: Some(ToolJob {
            program: "node",
            args: &["{script}", "{input}", "{frames}", "90", "1280", "720"],
            label: "Render an HTML page to a WebM clip",
            extension: "webm",
            seconds_hint: 40,
            input: Some(JobInput {
                label: "HTML page",
                extensions: &["html", "htm"],
            }),
            sources: &[],
            script: Some(ToolScript {
                file: "render.js",
                contents: HTML_RENDER_SCRIPT,
            }),
            output: JobOutput::Folder,
            // VP9 for the same reason the glTF stitch chose it: the whitelisted FFmpeg
            // build carries libvpx-vp9, the image2 demuxer and the webm muxer on every
            // host, while x264 is the platforms' hardware encoders.
            stitch: Some(CommandSpec::new(
                "ffmpeg",
                &[
                    "-y",
                    "-hide_banner",
                    "-framerate",
                    "30",
                    "-i",
                    "{frames}/frame-%04d.png",
                    "-c:v",
                    "libvpx-vp9",
                    "-crf",
                    "32",
                    "-b:v",
                    "0",
                    "-row-mt",
                    "1",
                    "-pix_fmt",
                    "yuv420p",
                    "{output}",
                ],
            )),
        }),
        outputs: &[OutputKind::Video, OutputKind::ImageSequence],
        project_scoped: true,
        removable: true,
        platforms: ALL,
        remove_hint: "Delete the renderer folder; it is installed per project and OR stores nothing else.",
        update_hint: "Run npm update inside the renderer folder.",
    },
    ToolDescriptor {
        id: "blender",
        name: "Blender renderer",
        category: ToolCategory::Animation,
        summary: "Render a Blender scene — a .blend file or a .py script — headlessly and save it as a video or an image sequence.",
        benefit: "A 3D shot built in Blender becomes a clip, and the scene stays the source: OR runs no Blender code and carries no Blender, and the file that produced the render is recorded beside it.",
        license: "GPL-2.0-or-later (Blender)",
        license_note: Some(
            "Blender is GPL, and OR links none of it: the binary is the person's own install, launched as a separate process exactly as its own documentation launches it. Nothing GPL is distributed with OR.",
        ),
        homepage: "https://www.blender.org",
        install_page: "https://www.blender.org/download/",
        install_commands: &[
            InstallCommand {
                platform: Platform::MacOs,
                command: "brew install --cask blender",
                note: "Per machine. The cask puts `blender` on PATH, which is how OR finds it.",
            },
            InstallCommand {
                platform: Platform::Windows,
                command: "winget install --id BlenderFoundation.Blender",
                note: "Per machine; add the install folder to PATH if `blender` is not found.",
            },
            InstallCommand {
                platform: Platform::Linux,
                command: "sudo apt-get install blender",
                note: "Per machine; the distribution package is a full build with the Workbench and EEVEE engines.",
            },
        ],
        size_hint: "about 300 MB for the application",
        runtime: "Blender 4.x",
        gui_program: None,
        requires_capabilities: &[],
        describe: None,
        probe: CommandSpec::new("blender", &["--background", "--version"]),
        run: None,
        package: None,
        job: Some(ToolJob {
            // `--factory-startup` so a person's own preferences, add-ons and startup file
            // cannot change what a render looks like; `--python` runs the author's scene.
            program: "blender",
            args: &[
                "--background",
                "--factory-startup",
                "--python",
                "{script}",
                "--",
                "{input}",
                "{frames}",
                "90",
                "30",
                "1280",
                "720",
            ],
            label: "Render a Blender scene to a WebM clip",
            extension: "webm",
            seconds_hint: 180,
            input: Some(JobInput {
                label: "Blender scene",
                extensions: &["blend", "py"],
            }),
            sources: &[],
            script: Some(ToolScript {
                file: "render.py",
                contents: BLENDER_RENDER_SCRIPT,
            }),
            output: JobOutput::Folder,
            stitch: Some(CommandSpec::new(
                "ffmpeg",
                &[
                    "-y",
                    "-hide_banner",
                    "-framerate",
                    "30",
                    "-i",
                    "{frames}/frame-%04d.png",
                    "-c:v",
                    "libvpx-vp9",
                    "-crf",
                    "32",
                    "-b:v",
                    "0",
                    "-row-mt",
                    "1",
                    "-pix_fmt",
                    "yuv420p",
                    "{output}",
                ],
            )),
        }),
        outputs: &[OutputKind::Video, OutputKind::ImageSequence],
        project_scoped: false,
        removable: true,
        platforms: &[Platform::MacOs, Platform::Windows, Platform::Linux],
        remove_hint: "Uninstall it with the same package manager that installed it.",
        update_hint: "Upgrade it with the same package manager that installed it.",
    },
    ToolDescriptor {
        id: "manim",
        name: "Manim renderer",
        category: ToolCategory::Animation,
        summary: "Draw a Manim scene — its own shapes, its own animations — with Manim's own renderer and save it as a video clip.",
        benefit: "A mathematical animation written the way Manim's documentation shows becomes a clip, and the scene stays the source: OR runs no Python of its own and carries no Manim, and the file that produced the render is recorded beside it.",
        license: "MIT (Manim Community)",
        license_note: Some(
            "Runs the Manim a person installed; OR bundles neither Python nor Manim, and the renderer is started exactly as its own documentation starts it.",
        ),
        homepage: "https://www.manim.community",
        install_page: "https://docs.manim.community/en/stable/installation.html",
        install_commands: &[
            InstallCommand {
                platform: Platform::MacOs,
                command: "python3 -m pip install manim",
                note: "Per machine; Manim needs cairo and pango, which Homebrew provides.",
            },
            InstallCommand {
                platform: Platform::Windows,
                command: "python -m pip install manim",
                note: "Per machine; the installer fetches the cairo and pango wheels.",
            },
            InstallCommand {
                platform: Platform::Linux,
                command: "python3 -m pip install manim",
                note: "Per machine; needs python3-dev plus the cairo and pango development packages.",
            },
        ],
        size_hint: "about 200 MB with its dependencies",
        runtime: "Python 3 and Manim Community",
        gui_program: None,
        requires_capabilities: &[],
        describe: None,
        // Manim's CLI is `manim --version`, and asking it is the cheapest true answer to
        // "is the renderer this build expects actually installed".
        probe: CommandSpec::new("manim", &["--version"]),
        // It DOES have a command line, but the run OR offers must write to a path the
        // caller names, which `manim` alone cannot do — so the script is the program and
        // `manim` is what it drives. Same shape as the other companions: one entry point.
        run: None,
        package: None,
        job: Some(ToolJob {
            program: "python3",
            args: &["{script}", "{input}", "{output}", "", "l"],
            label: "Render a Manim scene to an MP4 clip",
            extension: "mp4",
            seconds_hint: 120,
            input: Some(JobInput {
                label: "Manim scene",
                extensions: &["py"],
            }),
            sources: &[],
            script: Some(ToolScript {
                file: "render.py",
                contents: MANIM_RENDER_SCRIPT,
            }),
            // A FILE, not a folder: Manim renders and muxes one video itself, so there is
            // nothing to stitch and no `JobOutput::Folder` claim to make.
            output: JobOutput::File,
            stitch: None,
        }),
        outputs: &[OutputKind::Video],
        // Installed per machine, exactly like the other companions: one Manim serves
        // every project, and a per-project Python environment is a thing the person's
        // own tooling decides.
        project_scoped: false,
        removable: true,
        platforms: &[Platform::MacOs, Platform::Windows, Platform::Linux],
        remove_hint: "Uninstall it with `python3 -m pip uninstall manim`.",
        update_hint: "Upgrade it with `python3 -m pip install --upgrade manim`.",
    },
    ToolDescriptor {
        id: "rive",
        name: "Rive renderer",
        category: ToolCategory::Animation,
        summary: "Draw a Rive artboard or state machine with the official runtime and save it as a video or an image sequence.",
        benefit: "A Rive animation becomes a clip at the length and size the project needs, and the .riv stays the source: the runtime draws it, OR carries no Rive code, and every frame the render showed is a frame the person chose.",
        // The MIT licence was read from the runtime's own LICENSE file, not from a
        // badge, before this entry existed (ADR 0025).
        license: "MIT (rive-runtime)",
        license_note: Some(
            "The runtime is MIT. OR links none of it: the helper is a separate program OR builds from a pinned checkout and launches, so a project that uses no Rive content needs none of this installed.",
        ),
        homepage: "https://github.com/rive-app/rive-runtime",
        install_page: "https://rive.app/docs/runtimes/cpp/getting-started",
        install_commands: &[
            InstallCommand {
                platform: Platform::MacOs,
                command: "RIVE_RUNTIME_SRC=\"${RIVE_RUNTIME_SRC:-$HOME/rive-runtime}\" bash build_rive_companion.sh",
                note: "Clone rive-runtime at runtime-v0.1.830, run its build, then this script; Xcode's clang is the toolchain.",
            },
            InstallCommand {
                platform: Platform::Windows,
                // Windows has no `bash` on PATH even when Git for Windows is installed:
                // it ships bash in its own folder, which is where the runtime's build
                // expects it too. Naming the program by its full path is what makes this
                // command work on a machine where `bash` alone answers "not recognized".
                command: "\"%ProgramFiles%\\Git\\bin\\bash.exe\" -lc \"RIVE_RUNTIME_SRC=${RIVE_RUNTIME_SRC:-$USERPROFILE/rive-runtime} bash build_rive_companion.sh\"",
                note: "Needs Git for Windows (its bash is named by full path because Windows keeps it off PATH) and Visual Studio Build Tools with the C++ workload; the script finds Visual Studio itself and builds the runtime with the MSVC toolset.",
            },
            InstallCommand {
                platform: Platform::Linux,
                command: "RIVE_RUNTIME_SRC=\"${RIVE_RUNTIME_SRC:-$HOME/rive-runtime}\" bash build_rive_companion.sh",
                note: "Needs clang, make and the EGL/GL development headers; Mesa's surfaceless platform is what makes it work without a display.",
            },
        ],
        size_hint: "about 30 MB for the helper",
        runtime: "A compiled helper; no browser and no Node.js",
        gui_program: None,
        // The helper is what OR probes, because it is what OR launches. A checkout of
        // the runtime is a build input, not something a probe should find.
        requires_capabilities: &["describe", "artboard", "state-machine"],
        describe: Some(CommandSpec::new("rive-render", &["--describe", "{input}"])),
        probe: CommandSpec::new("rive-render", &["--version"]),
        // The helper takes a file and writes frames; there is no interactive mode,
        // so there is nothing OR may launch directly.
        run: None,
        package: None,
        job: Some(ToolJob {
            program: "rive-render",
            args: &["{input}", "{frames}", "90", "30", "1280", "720"],
            label: "Render a Rive file to a WebM clip",
            extension: "webm",
            seconds_hint: 40,
            input: Some(JobInput {
                label: "Rive file",
                extensions: &["riv"],
            }),
            sources: RIVE_BUILD_SOURCES,
            script: Some(ToolScript {
                file: "build_rive_companion.sh",
                contents: RIVE_BUILD_SCRIPT,
            }),
            output: JobOutput::Folder,
            // VP9, for the reason the glTF and HTML stitches give: it is the one
            // encoder every supported FFmpeg build carries, while x264 is the
            // platforms' hardware encoders.
            stitch: Some(CommandSpec::new(
                "ffmpeg",
                &[
                    "-y",
                    "-hide_banner",
                    "-framerate",
                    "30",
                    "-i",
                    "{frames}/frame-%04d.png",
                    "-c:v",
                    "libvpx-vp9",
                    "-crf",
                    "32",
                    "-b:v",
                    "0",
                    "-row-mt",
                    "1",
                    "-pix_fmt",
                    "yuv420p",
                    "{output}",
                ],
            )),
        }),
        outputs: &[
            OutputKind::Rive,
            OutputKind::Video,
            OutputKind::ImageSequence,
        ],
        project_scoped: true,
        removable: true,
        platforms: ALL,
        remove_hint: "Delete the rive-render helper; OR stores nothing else.",
        update_hint: "Rebuild against a newer rive-runtime tag with build_rive_companion.sh.",
    },
];

/// The catalog entry for an id, if the build carries one.
pub fn tool(id: &str) -> Option<&'static ToolDescriptor> {
    TOOLS.iter().find(|tool| tool.id == id)
}

/// The tools that can run on a platform, in catalog order.
pub fn tools_for(platform: Platform) -> impl Iterator<Item = &'static ToolDescriptor> {
    TOOLS.iter().filter(move |tool| tool.supports(platform))
}

/// What a probe found.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolState {
    /// The executable answered with a version.
    Ready,
    /// The executable is not on PATH.
    Missing,
    /// The executable ran but did not answer like a working tool.
    Failed,
    /// The catalog knows the tool but not on this platform.
    Unsupported,
    /// The tool is installed inside a project, so a machine-wide probe cannot
    /// answer for it.
    ProjectScoped,
}

impl ToolState {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Ready => "Ready",
            Self::Missing => "Not installed",
            Self::Failed => "Needs attention",
            Self::Unsupported => "Not supported here",
            Self::ProjectScoped => "Installed per project",
        }
    }
}

/// One tool's detection result.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ToolStatus {
    pub id: String,
    pub state: ToolState,
    /// The resolved executable, when one was found.
    pub executable: Option<String>,
    /// The version the tool reported, normalized to digits and dots.
    pub version: Option<String>,
    /// One line a person can act on: the error, or what was found.
    pub detail: String,
}

/// The result of running one command.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CommandOutput {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

/// Runs a program. The app, the CLI and tests supply different implementations;
/// the probe policy above never spawns anything itself.
pub trait CommandRunner {
    fn run(&self, program: &str, args: &[&str]) -> Result<CommandOutput, String>;

    /// Runs in a stated working directory, because a project-scoped tool is
    /// found relative to the folder that holds it, not from the app's own.
    ///
    /// The default ignores the folder so a runner that only knows one place
    /// still answers; the probe policy decides what a miss means.
    fn run_in(
        &self,
        program: &str,
        args: &[&str],
        _directory: Option<&std::path::Path>,
    ) -> Result<CommandOutput, String> {
        self.run(program, args)
    }
}

/// Extracts the first version-looking token from a tool's output.
///
/// Handles `v24.19.0`, `ffmpeg version 9.0.1 Copyright`, `Blender 4.3.2` and
/// `Inkscape 1.4 (e7c3feb100, 2024-10-09)`. Returns digits and dots only, so a
/// screen never has to trim a vendor banner itself.
pub fn parse_version(output: &str) -> Option<String> {
    for token in output.split(|character: char| {
        character.is_whitespace() || matches!(character, ',' | ';' | '(' | ')' | '[' | ']')
    }) {
        let token = token.trim_start_matches('v');
        // Take the leading version-shaped run, then stop at a distributor
        // suffix: Debian's `7.1.5-0+deb13u1` must report 7.1.5, not 7.1.
        let token: String = token
            .chars()
            .take_while(|character| character.is_ascii_digit() || *character == '.')
            .collect();
        let token = token.trim_end_matches('.');
        let mut parts = token.split('.');
        let major = parts.next()?;
        if major.is_empty() || !major.chars().all(|character| character.is_ascii_digit()) {
            continue;
        }
        let mut version = String::from(major);
        for (dots, part) in parts.enumerate() {
            if dots == 2 || part.is_empty() || !part.chars().all(|c| c.is_ascii_digit()) {
                break;
            }
            version.push('.');
            version.push_str(part);
        }
        return Some(version);
    }
    None
}

/// Probes one catalog entry through the caller's runner.
pub fn probe_tool(
    descriptor: &ToolDescriptor,
    platform: Platform,
    runner: &dyn CommandRunner,
) -> ToolStatus {
    probe_tool_in(descriptor, platform, runner, None)
}

/// The same probe, with the folder a project-scoped tool is installed into.
///
/// A tool that lives in a folder of its own (the Lottie renderer installed by
/// this app, for instance) cannot be found from wherever the app happens to be
/// running: its package resolves relative to that folder. With a folder stated,
/// the probe runs there, so "installed" means found and answering rather than
/// a state the catalog asserted.
pub fn probe_tool_in(
    descriptor: &ToolDescriptor,
    platform: Platform,
    runner: &dyn CommandRunner,
    directory: Option<&std::path::Path>,
) -> ToolStatus {
    if descriptor.project_scoped {
        let Some(directory) = directory else {
            return ToolStatus {
                id: descriptor.id.to_owned(),
                state: ToolState::ProjectScoped,
                executable: None,
                version: None,
                detail: format!(
                    "{} is installed inside a project. OR uses it while that project is \
                     open; run the setup command below in the project folder.",
                    descriptor.name
                ),
            };
        };
        if !directory.is_dir() {
            return ToolStatus {
                id: descriptor.id.to_owned(),
                state: ToolState::Missing,
                executable: None,
                version: None,
                detail: format!(
                    "{} is not set up for this app yet. Its own folder is {}; setup \
                     installs it there, and every project can then use it.",
                    descriptor.name,
                    directory.display()
                ),
            };
        }
        // A folder install is answered from the package's own manifest. The
        // Lottie and glTF packages do not promise a `--version` flag, so a
        // probe that ran one would call a good install "needs attention".
        if let Some(package) = descriptor.package {
            return match installed_package_version(directory, package) {
                Some(version) => ToolStatus {
                    id: descriptor.id.to_owned(),
                    state: ToolState::Ready,
                    executable: None,
                    version: Some(version),
                    detail: format!(
                        "{} is installed in OR's companion folder: {}.",
                        descriptor.name,
                        directory.display()
                    ),
                },
                None => ToolStatus {
                    id: descriptor.id.to_owned(),
                    state: ToolState::Missing,
                    executable: None,
                    version: None,
                    detail: format!(
                        "{} is not in OR's companion folder {} yet. Setup installs it \
                         there; Uninstall removes it, and nothing else on this machine \
                         changes.",
                        descriptor.name,
                        directory.display()
                    ),
                },
            };
        }
    }

    if !descriptor.supports(platform) {
        return ToolStatus {
            id: descriptor.id.to_owned(),
            state: ToolState::Unsupported,
            executable: None,
            version: None,
            detail: format!(
                "{} is not available on {}.",
                descriptor.name,
                platform.label()
            ),
        };
    }

    let command = descriptor.probe;
    let directory = if descriptor.project_scoped {
        directory
    } else {
        None
    };
    match runner.run_in(command.program, command.args, directory) {
        Ok(output) => {
            let text = if output.stdout.trim().is_empty() {
                &output.stderr
            } else {
                &output.stdout
            };
            let version = output.success.then(|| parse_version(text)).flatten();
            // A helper that answers the version but not the options this build asks for
            // is an OLD helper, and calling it ready sends the failure to the panel — to
            // the first question, several clicks later, where it reads as a broken
            // feature rather than a stale install.
            if let Some(found) = version.as_deref() {
                let missing: Vec<&str> = descriptor
                    .requires_capabilities
                    .iter()
                    .copied()
                    .filter(|capability| !text.contains(capability))
                    .collect();
                if !missing.is_empty() {
                    return ToolStatus {
                        id: descriptor.id.to_owned(),
                        state: ToolState::Failed,
                        executable: Some(command.program.to_owned()),
                        version: Some(found.to_owned()),
                        detail: format!(
                            "{} {} is older than this build of OR: it does not answer {}. \
                             Run the setup command again to rebuild it.",
                            descriptor.name,
                            found,
                            missing.join(", ")
                        ),
                    };
                }
            }
            if let Some(found) = version.as_deref() {
                return ToolStatus {
                    id: descriptor.id.to_owned(),
                    state: ToolState::Ready,
                    executable: Some(command.program.to_owned()),
                    version: Some(found.to_owned()),
                    detail: match directory {
                        Some(directory) => format!(
                            "{} is installed in OR's companion folder: {}.",
                            descriptor.name,
                            directory.display()
                        ),
                        None => format!("{} answered.", descriptor.name),
                    },
                };
            }
            ToolStatus {
                id: descriptor.id.to_owned(),
                state: ToolState::Failed,
                executable: Some(command.program.to_owned()),
                version,
                detail: first_line(text).unwrap_or_else(|| {
                    format!(
                        "{} ran but did not print a version; the installed build may be incomplete.",
                        descriptor.name
                    )
                }),
            }
        }
        Err(error) => ToolStatus {
            id: descriptor.id.to_owned(),
            state: ToolState::Missing,
            executable: None,
            version: None,
            detail: if error.trim().is_empty() {
                format!("{} was not found on PATH.", descriptor.name)
            } else {
                first_line(&error).unwrap_or_else(|| format!("{} was not found.", descriptor.name))
            },
        },
    }
}

/// The version of [package] installed under [directory], if it is there.
fn installed_package_version(directory: &std::path::Path, package: &str) -> Option<String> {
    let manifest = directory
        .join("node_modules")
        .join(package)
        .join("package.json");
    let text = std::fs::read_to_string(manifest).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    let version = value.get("version")?.as_str()?.trim();
    (!version.is_empty()).then(|| version.to_owned())
}

/// Probes every tool the platform supports.
pub fn probe_all(platform: Platform, runner: &dyn CommandRunner) -> Vec<ToolStatus> {
    tools_for(platform)
        .map(|descriptor| probe_tool(descriptor, platform, runner))
        .collect()
}

fn first_line(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
    const LIMIT: usize = 240;
    if line.chars().count() <= LIMIT {
        return Some(line.to_owned());
    }
    Some(line.chars().take(LIMIT).collect::<String>() + "…")
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeRunner {
        answers: Vec<(&'static str, Result<CommandOutput, String>)>,
        directories: std::cell::RefCell<Vec<Option<std::path::PathBuf>>>,
    }

    impl FakeRunner {
        fn new(answers: Vec<(&'static str, Result<CommandOutput, String>)>) -> Self {
            Self {
                answers,
                directories: std::cell::RefCell::new(Vec::new()),
            }
        }
    }

    impl CommandRunner for FakeRunner {
        fn run(&self, program: &str, _args: &[&str]) -> Result<CommandOutput, String> {
            self.answers
                .iter()
                .find(|(name, _)| *name == program)
                .map(|(_, answer)| answer.clone())
                .unwrap_or_else(|| Err(format!("{program}: command not found")))
        }

        fn run_in(
            &self,
            program: &str,
            args: &[&str],
            directory: Option<&std::path::Path>,
        ) -> Result<CommandOutput, String> {
            self.directories
                .borrow_mut()
                .push(directory.map(std::path::Path::to_path_buf));
            self.run(program, args)
        }
    }

    fn answer(stdout: &str) -> Result<CommandOutput, String> {
        Ok(CommandOutput {
            success: true,
            stdout: stdout.to_owned(),
            stderr: String::new(),
        })
    }

    /// A helper from an older OR is NOT ready, even though it answers `--version`.
    ///
    /// The defect this pins was found by running the shipped verbs: an installed
    /// `rive-render` answered `rive-render 0.1.830 (…)` and replied "not enough
    /// arguments" to `--describe`, while the panel had already been told the tool was
    /// ready — so the failure showed up several clicks later, reading as a broken
    /// feature rather than a stale install.
    #[test]
    fn a_helper_that_does_not_answer_what_this_build_asks_is_not_ready() {
        let rive = tool("rive").expect("the rive entry exists");
        assert!(
            !rive.requires_capabilities.is_empty(),
            "the rive helper is installed once and outlives the OR that built it"
        );

        // An OLD helper: a version, and none of the options.
        // The folder must EXIST: a project-scoped tool is "not set up" before its own
        // folder does, and that answer would hide the question this lane asks.
        let folder = or_scratch::Scratch::new("rive-probe");
        let stale = FakeRunner::new(vec![(
            "rive-render",
            Ok(CommandOutput {
                success: true,
                stdout: "rive-render 0.1.830 (rive-runtime runtime-v0.1.830)\n".to_owned(),
                stderr: String::new(),
            }),
        )]);
        let status = probe_tool_in(rive, Platform::Linux, &stale, Some(folder.path()));
        assert_eq!(
            status.state,
            ToolState::Failed,
            "an old helper must not read as ready: {}",
            status.detail
        );
        assert!(
            status.detail.contains("older than this build"),
            "the sentence says what is wrong: {}",
            status.detail
        );
        assert!(
            status.detail.contains("describe"),
            "the sentence names the missing answer: {}",
            status.detail
        );

        // A CURRENT helper states them, and is ready.
        let current = FakeRunner::new(vec![(
            "rive-render",
            Ok(CommandOutput {
                success: true,
                stdout: "rive-render 0.1.830 (rive-runtime runtime-v0.1.830) \
                         options: describe artboard state-machine animation\n"
                    .to_owned(),
                stderr: String::new(),
            }),
        )]);
        let status = probe_tool_in(rive, Platform::Linux, &current, Some(folder.path()));
        assert_eq!(status.state, ToolState::Ready, "{}", status.detail);
        assert_eq!(status.version.as_deref(), Some("0.1.830"));
    }

    #[test]
    fn catalog_ids_are_unique_and_described() {
        let mut ids: Vec<&str> = TOOLS.iter().map(|tool| tool.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), TOOLS.len(), "tool ids must be unique");
        for tool in TOOLS {
            assert!(!tool.summary.is_empty(), "{} has no summary", tool.id);
            assert!(!tool.benefit.is_empty(), "{} has no benefit", tool.id);
            assert!(!tool.license.is_empty(), "{} has no licence", tool.id);
            assert!(
                tool.install_page.starts_with("https://"),
                "{} has no https install page",
                tool.id
            );
            assert!(!tool.platforms.is_empty(), "{} has no platforms", tool.id);
            assert!(
                !tool.project_scoped || tool.removable,
                "{} is project scoped but cannot be removed",
                tool.id
            );
        }
    }

    #[test]
    fn every_platform_has_an_install_command_for_machine_scoped_tools() {
        for tool in TOOLS.iter().filter(|tool| !tool.project_scoped) {
            for platform in tool.platforms {
                assert!(
                    tool.install_command(*platform).is_some(),
                    "{} has no install command for {}",
                    tool.id,
                    platform.label()
                );
            }
        }
    }

    #[test]
    fn version_parsing_handles_real_banners() {
        assert_eq!(parse_version("v24.19.0"), Some("24.19.0".to_owned()));
        assert_eq!(
            parse_version("ffmpeg version 9.0.1 Copyright (c) 2000-2026"),
            Some("9.0.1".to_owned())
        );
        assert_eq!(parse_version("Blender 4.3.2"), Some("4.3.2".to_owned()));
        assert_eq!(
            parse_version("Inkscape 1.4 (e7c3feb100, 2024-10-09)"),
            Some("1.4".to_owned())
        );
        assert_eq!(
            parse_version("ffmpeg version 7.1.5-0+deb13u1 Copyright (c) 2000-2026"),
            Some("7.1.5".to_owned())
        );
        assert_eq!(parse_version("no digits here"), None);
        assert_eq!(parse_version(""), None);
    }

    #[test]
    fn a_ready_tool_must_answer_with_a_version() {
        let runner = FakeRunner::new(vec![("ffmpeg", answer("ffmpeg version 9.0.1\n"))]);
        let status = probe_tool(tool("ffmpeg").unwrap(), Platform::Linux, &runner);
        assert_eq!(status.state, ToolState::Ready);
        assert_eq!(status.version.as_deref(), Some("9.0.1"));

        let runner = FakeRunner::new(vec![(
            "ffmpeg",
            Ok(CommandOutput {
                success: true,
                stdout: String::new(),
                stderr: String::new(),
            }),
        )]);
        let status = probe_tool(tool("ffmpeg").unwrap(), Platform::Linux, &runner);
        assert_eq!(status.state, ToolState::Failed);
    }

    #[test]
    fn a_missing_executable_is_reported_as_missing_not_failed() {
        let runner = FakeRunner::new(vec![]);
        let status = probe_tool(tool("node").unwrap(), Platform::MacOs, &runner);
        assert_eq!(status.state, ToolState::Missing);
        assert!(status.detail.contains("not found"));
    }

    #[test]
    fn a_folder_scoped_tool_is_answered_from_its_own_folder() {
        let folder =
            std::env::temp_dir().join(format!("or-companion-{}-{}", std::process::id(), line!()));
        std::fs::create_dir_all(folder.join("node_modules/puppeteer-lottie")).expect("folder");
        std::fs::write(
            folder.join("node_modules/puppeteer-lottie/package.json"),
            r#"{"name":"puppeteer-lottie","version":"1.2.3"}"#,
        )
        .expect("manifest");
        let runner = FakeRunner::new(vec![]);

        let status = probe_tool_in(
            tool("lottie").unwrap(),
            Platform::MacOs,
            &runner,
            Some(&folder),
        );
        // A tool installed by this app lives in a folder of its own. The
        // manifest there is the fact, so a good install never reads as
        // "needs attention" because the package has no `--version` flag.
        assert_eq!(status.state, ToolState::Ready);
        assert_eq!(status.version.as_deref(), Some("1.2.3"));
        assert!(
            status.detail.contains(&folder.display().to_string()),
            "{}",
            status.detail
        );
        assert!(runner.directories.borrow().is_empty());

        // A folder with no package in it is a missing install, not a state that
        // claims something is set up.
        let empty = folder.join("empty");
        std::fs::create_dir_all(&empty).expect("empty folder");
        let status = probe_tool_in(
            tool("lottie").unwrap(),
            Platform::MacOs,
            &runner,
            Some(&empty),
        );
        assert_eq!(status.state, ToolState::Missing);
        assert!(status.detail.contains("not in OR's companion folder"));

        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_folder_without_a_package_still_probes_when_it_has_no_package_name() {
        // A future entry may install something that is not an npm package; the
        // probe then runs inside the folder rather than inventing an answer.
        let folder = std::env::temp_dir().join(format!(
            "or-companion-probe-{}-{}",
            std::process::id(),
            line!()
        ));
        std::fs::create_dir_all(&folder).expect("folder");
        let mut descriptor = tool("lottie").unwrap().clone();
        descriptor.package = None;
        let runner = FakeRunner::new(vec![("npx", answer("puppeteer-lottie 4.5.6\n"))]);
        let status = probe_tool_in(&descriptor, Platform::MacOs, &runner, Some(&folder));
        assert_eq!(status.state, ToolState::Ready);
        assert_eq!(status.version.as_deref(), Some("4.5.6"));
        assert_eq!(runner.directories.borrow().len(), 1);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_project_scoped_tool_without_a_folder_is_not_claimed_installed() {
        let runner = FakeRunner::new(vec![]);
        let status = probe_tool(tool("lottie").unwrap(), Platform::MacOs, &runner);
        assert_eq!(status.state, ToolState::ProjectScoped);
        assert!(runner.directories.borrow().is_empty());

        let nowhere = std::env::temp_dir().join("or-companion-definitely-absent");
        let status = probe_tool_in(
            tool("lottie").unwrap(),
            Platform::MacOs,
            &runner,
            Some(&nowhere),
        );
        assert_eq!(status.state, ToolState::Missing);
        assert!(status.detail.contains("not set up"), "{}", status.detail);
    }

    #[test]
    fn a_tool_outside_its_platforms_is_unsupported() {
        let mut descriptor = tool("ffmpeg").unwrap().clone();
        descriptor.platforms = &[Platform::MacOs];
        let runner = FakeRunner::new(vec![]);
        let status = probe_tool(&descriptor, Platform::Linux, &runner);
        assert_eq!(status.state, ToolState::Unsupported);
    }

    /// The HTML adapter is a SIDECAR, and the lane says so in the catalog's own terms.
    ///
    /// It is the adapter the code-to-video row names, and the reason it is a companion
    /// rather than a renderer is the same one the Lottie and glTF entries carry: a
    /// browser is a JavaScript runtime and a second renderer beside wgpu, and both are
    /// outside what this project's review allows inside the product.
    /// The Rive adapter is a companion that draws frames with the OFFICIAL runtime.
    ///
    /// Two claims, and the second is the one ADR 0025 rests on:
    ///
    ///   1. it is shaped like every other companion — a job that writes `frame-NNNN.png`
    ///      and a stitch that turns them into one file, so the panel has one thing to
    ///      name and the image sequence is a real output;
    ///   2. it runs a COMPILED HELPER, not a script, because the runtime is C++. That is
    ///      why `package` is `None`: there is no npm package to install, and a probe
    ///      that named one would send a person looking for something that does not
    ///      exist. What the project ships instead is the build recipe, embedded, so the
    ///      install step is a script OR owns.
    ///
    /// `run` is `None` for the same reason the glTF and HTML entries are: there is no
    /// interactive mode to launch, only a job to start.
    #[test]
    fn the_rive_adapter_draws_with_the_official_runtime_it_builds() {
        let tool = tool("rive").expect("the rive adapter is in the catalogue");
        assert_eq!(tool.name, "Rive renderer");
        assert_eq!(tool.category, ToolCategory::Animation);
        assert!(tool.project_scoped, "a helper is built per project");
        assert!(tool.supports(Platform::Linux));
        assert!(tool.supports(Platform::MacOs));
        assert!(tool.supports(Platform::Windows));

        // A compiled helper, so no npm package — and the licence names the runtime the
        // helper is built from, not a package manager's copy.
        assert!(
            tool.package.is_none(),
            "the Rive helper is a compiled program, so there is no package to install"
        );
        assert!(
            tool.license.contains("rive-runtime"),
            "the licence names the runtime that actually ships: {}",
            tool.license
        );

        let job = tool.job.expect("the rive adapter runs a job");
        assert_eq!(job.program, "rive-render");
        assert_eq!(job.input.expect("an input").extensions, &["riv"]);
        assert_eq!(
            job.output,
            JobOutput::Folder,
            "frames are written, then stitched"
        );
        assert_eq!(job.extension, "webm");
        // The build recipe is embedded so the install step is reproducible; it is not a
        // runtime script, which is why nothing here is executed by a job.
        let script = job
            .script
            .expect("the build recipe travels with the product");
        assert_eq!(script.file, "build_rive_companion.sh");
        assert!(
            script
                .contents
                .contains("RIVE_RUNTIME_TAG=\"runtime-v0.1.830\""),
            "the pinned tag lives in the recipe itself, so a version bump is one edit"
        );
        // The helper answers `--version` with that same tag, which is what makes the
        // probe meaningful: a helper built for an older runtime refuses a newer file,
        // and a person who can read the version knows which side to update.
        assert!(
            script.contents.contains("OR_RIVE_RUNTIME_TAG"),
            "the tag is compiled into the helper, so `--version` can report it"
        );
        assert!(
            script.contents.contains("-DRIVE_DESKTOP_GL"),
            "the recipe must carry the runtime's own feature macros; without them the \
             helper and the archives disagree about a class layout and the first artboard \
             allocation aborts"
        );

        // Frames plus one stitched file, exactly like glTF and HTML.
        assert!(job.stitch.is_some(), "the frames become one clip");
        assert!(tool.outputs.contains(&OutputKind::Rive));
        assert!(tool.outputs.contains(&OutputKind::Video));
        assert!(OutputKind::Rive.is_structured());
        assert!(
            !tool.outputs.contains(&OutputKind::ProjectManifest),
            "a flat render does not claim to be a project"
        );
    }

    /// The HTML adapter reaches an ES module, which is how every JS drawing library loads.
    ///
    /// The row's sentence is "no Motion Canvas/Three/D3/… ADAPTER". The fixture that answers
    /// it is a page whose drawing code is `type="module"` and draws into a CANVAS, because
    /// that is the shape p5.js, D3, Three.js and PixiJS all have. A capture path that could
    /// only reach a classic script would mean each of those needs an adapter of its own.
    ///
    /// The lane asserts the SHAPE of the fixture rather than running Chromium: a lib test
    /// cannot start a browser, and a lane that skipped when one was absent would be a green
    /// lane on the machines that never run it. What it can prove is that the shipped fixture
    /// is a module that draws to a canvas and defines `window.frame` — the three properties
    /// the capture path has to reach — and that the script documents the same contract.
    #[test]
    fn the_html_fixture_is_a_module_that_draws_to_a_canvas() {
        let fixture = include_str!("../../../scripts/html-render/or-module-title.html");
        assert!(
            fixture.contains("type=\"module\""),
            "a classic script would not exercise the module path"
        );
        assert!(
            fixture.contains("<canvas"),
            "the libraries this answers for draw into a canvas, not the DOM"
        );
        assert!(
            fixture.contains("window.frame"),
            "a module runs in its own scope, so the driver must be put on window explicitly"
        );
        assert!(
            HTML_RENDER_SCRIPT.contains("ES MODULE"),
            "the shipped script must say which shape it reaches, so the next reader does not \
             assume a classic script is required"
        );
    }

    #[test]
    /// Manim is a scene engine reached through its own CLI, and the adapter adds one
    /// thing that CLI will not do: name its output FILE.
    ///
    /// The claims here are the ones that decide whether the panel can drive it at all —
    /// the program, the input it asks for, the file it promises, and the fact that it
    /// claims no image sequence, because Manim muxes one video itself.
    /// Blender is an application reached headlessly, and the adapter adds the one thing
    /// a companion job must be able to say: where the frames go.
    fn the_blender_adapter_renders_frames_headlessly_and_stitches_them() {
        let descriptor = tool("blender").expect("the catalog names the blender renderer");
        assert_eq!(descriptor.name, "Blender renderer");
        assert_eq!(descriptor.category, ToolCategory::Animation);
        assert!(
            !descriptor.project_scoped,
            "one Blender install serves every project"
        );
        assert_eq!(descriptor.package, None, "an application, not a package");
        assert!(
            descriptor.run.is_none(),
            "the script owns the frame path, so it is the entry point"
        );
        assert_eq!(
            descriptor.probe.program, "blender",
            "asking the application its own version is the cheapest true answer"
        );
        let job = descriptor.job.expect("the blender renderer has a job");
        assert_eq!(job.program, "blender");
        assert_eq!(job.extension, "webm");
        assert!(
            job.args.contains(&"--background"),
            "a render must not open a window on somebody's desktop"
        );
        assert!(
            job.args.contains(&"--factory-startup"),
            "a person's own preferences, add-ons and startup file must not change a render"
        );
        assert_eq!(
            job.input.expect("a job takes one file").extensions,
            &["blend", "py"],
            "a scene is a .blend saved from the application or a .py script"
        );
        assert!(
            job.script.is_some(),
            "the job runs the script this build ships"
        );
        assert_eq!(
            job.output,
            JobOutput::Folder,
            "Blender writes numbered frames"
        );
        assert!(
            job.stitch.is_some(),
            "the frames are stitched, because Blender writes frames rather than a file"
        );
        assert!(descriptor.outputs.contains(&OutputKind::Video));
        assert!(descriptor.outputs.contains(&OutputKind::ImageSequence));
    }

    #[test]
    fn the_manim_adapter_drives_its_own_cli_to_one_file() {
        let descriptor = tool("manim").expect("the catalog names the manim renderer");
        assert_eq!(descriptor.name, "Manim renderer");
        assert_eq!(descriptor.category, ToolCategory::Animation);
        assert!(
            !descriptor.project_scoped,
            "one Manim serves every project; a per-project Python environment is the \
             person's own tooling decision, not this catalog's"
        );
        assert_eq!(
            descriptor.package, None,
            "a pip package is a fact on PATH, not a manifest in OR's own folder"
        );
        // The CLI DOES exist, but the run OR offers must write where the caller says,
        // which `manim` alone cannot do — so the script is the program it starts.
        assert!(
            descriptor.run.is_none(),
            "the script owns the output path, so it is the entry point"
        );
        assert_eq!(
            descriptor.probe.program, "manim",
            "asking the renderer its own version is the cheapest true answer"
        );
        let job = descriptor.job.expect("the manim renderer has a job");
        assert_eq!(job.program, "python3");
        assert_eq!(job.extension, "mp4");
        assert_eq!(
            job.input.expect("a job takes one file").extensions,
            &["py"],
            "a Manim scene is a Python file and nothing else"
        );
        assert!(
            job.script.is_some(),
            "the job runs the script this build ships, not whatever `python3` finds"
        );
        assert_eq!(
            job.output,
            JobOutput::File,
            "Manim muxes the video itself, so the job promises a file rather than a folder"
        );
        assert!(
            job.stitch.is_none(),
            "nothing stitches what the renderer already muxed"
        );
        assert_eq!(descriptor.outputs, &[OutputKind::Video]);
        assert!(
            !OutputKind::ImageSequence.is_structured()
                || !descriptor.outputs.contains(&OutputKind::ImageSequence),
            "Manim writes one video, so it must not claim to write frames"
        );
    }

    #[test]
    fn the_html_adapter_is_a_sidecar_that_writes_frames_and_stitches_them() {
        let descriptor = tool("html").expect("the catalog names the html renderer");
        assert_eq!(descriptor.name, "HTML renderer");
        assert_eq!(descriptor.category, ToolCategory::Animation);
        assert!(
            descriptor.project_scoped,
            "a browser is installed per project, never per machine"
        );
        assert_eq!(
            descriptor.package,
            Some("puppeteer"),
            "the folder install is a fact on disk, probed through its own manifest"
        );
        // `run` is None on purpose: puppeteer has no command line of its own, so every
        // render goes through the script the project owns. A `run` here would give the
        // panel a command that draws nothing.
        assert!(
            descriptor.run.is_none(),
            "there is nothing to launch directly, only a job to start"
        );
        let job = descriptor.job.expect("the html renderer has a job");
        assert_eq!(job.program, "node");
        assert_eq!(job.extension, "webm");
        assert_eq!(
            job.input.expect("a job takes one file").extensions,
            &["html", "htm"],
            "the dialog offers the two extensions a browser opens"
        );
        assert!(
            job.script.is_some(),
            "the job runs the project's own script rather than whatever `node` finds"
        );
        assert_eq!(
            job.output,
            JobOutput::Folder,
            "the renderer writes frame-NNNN.png, which is what it claims"
        );
        assert!(
            job.stitch.is_some(),
            "frames are stitched into the one file the panel names"
        );
        // A flat render is deliberately NOT structured: the PAGE is the source, kept
        // beside the output, and the clip is ordinary media.
        assert!(descriptor.outputs.contains(&OutputKind::Video));
        assert!(!OutputKind::Video.is_structured());
        assert!(!descriptor.outputs.contains(&OutputKind::ProjectManifest));
    }

    #[test]
    fn structured_outputs_are_editable_and_video_is_not() {
        assert!(OutputKind::Svg.is_structured());
        assert!(OutputKind::Gltf.is_structured());
        assert!(!OutputKind::Video.is_structured());
        assert!(!OutputKind::Image.is_structured());
    }

    #[test]
    fn command_display_quotes_arguments_with_spaces() {
        let spec = CommandSpec::new("node", &["-e", "console.log(1)"]);
        assert_eq!(spec.display(), "node -e 'console.log(1)'");
    }
}
