//! Command-line arguments. Most people never pass any; these exist for scripts, tests and
//! for making the README images.

use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Start the tray app (the default).
    Run,
    /// Ask the running copy to open or close its flyout.
    Toggle,
    /// Ask the running copy to exit.
    Quit,
    Version,
    Help,
    /// Read the real audio devices once and write a short report.
    SelfTest {
        report: PathBuf,
    },
    /// Render the flyout with sample data to a PNG.
    Screenshot {
        file: PathBuf,
        light: bool,
        scale: f32,
    },
    /// Render every frame of the scripted demo as numbered PNGs.
    DemoFrames {
        dir: PathBuf,
        light: bool,
        scale: f32,
        fps: u32,
    },
}

pub const HELP: &str = "\
Lineout - a tiny audio control centre for Windows

  lineout                     start in the tray
  lineout --toggle            open or close the flyout of the running copy
  lineout --quit              close the running copy
  lineout --selftest FILE     write a report of the audio devices to FILE
  lineout --screenshot FILE   render the flyout with sample data  [--light] [--scale N]
  lineout --demo-frames DIR   render the demo animation as PNGs    [--light] [--scale N] [--fps N]
  lineout --version
";

pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Result<Command, String> {
    let mut args = args.into_iter();
    let mut command = Command::Run;
    let (mut light, mut scale, mut fps) = (false, None, None);
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().ok_or_else(|| format!("{name} needs a value"));
        match arg.as_str() {
            "--toggle" => command = Command::Toggle,
            "--quit" => command = Command::Quit,
            "--version" | "-V" => command = Command::Version,
            "--help" | "-h" | "/?" => command = Command::Help,
            "--selftest" => {
                command = Command::SelfTest {
                    report: value("--selftest")?.into(),
                }
            }
            "--screenshot" => {
                command = Command::Screenshot {
                    file: value("--screenshot")?.into(),
                    light: false,
                    scale: 2.0,
                };
            }
            "--demo-frames" => {
                command = Command::DemoFrames {
                    dir: value("--demo-frames")?.into(),
                    light: false,
                    scale: 1.5,
                    fps: 15,
                };
            }
            "--light" => light = true,
            "--scale" => {
                let text = value("--scale")?;
                let parsed = text.parse::<f32>().ok().filter(|s| (0.5..=4.0).contains(s));
                scale =
                    Some(parsed.ok_or_else(|| format!("--scale {text} is not between 0.5 and 4"))?);
            }
            "--fps" => {
                let text = value("--fps")?;
                let parsed = text.parse::<u32>().ok().filter(|f| (1..=60).contains(f));
                fps = Some(parsed.ok_or_else(|| format!("--fps {text} is not between 1 and 60"))?);
            }
            other => return Err(format!("unknown option {other}")),
        }
    }
    match &mut command {
        Command::Screenshot {
            light: l, scale: s, ..
        } => {
            *l = light;
            *s = scale.unwrap_or(*s);
        }
        Command::DemoFrames {
            light: l,
            scale: s,
            fps: f,
            ..
        } => {
            *l = light;
            *s = scale.unwrap_or(*s);
            *f = fps.unwrap_or(*f);
        }
        _ => {}
    }
    Ok(command)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(args: &[&str]) -> Result<Command, String> {
        parse(args.iter().map(|s| s.to_string()))
    }

    #[test]
    fn no_arguments_starts_the_app() {
        assert_eq!(run(&[]), Ok(Command::Run));
    }

    #[test]
    fn simple_commands() {
        assert_eq!(run(&["--toggle"]), Ok(Command::Toggle));
        assert_eq!(run(&["--quit"]), Ok(Command::Quit));
        assert_eq!(run(&["--version"]), Ok(Command::Version));
        assert_eq!(run(&["-h"]), Ok(Command::Help));
        assert_eq!(
            run(&["--selftest", "r.txt"]),
            Ok(Command::SelfTest {
                report: "r.txt".into()
            })
        );
    }

    #[test]
    fn options_apply_in_any_order() {
        let want = Command::DemoFrames {
            dir: "out".into(),
            light: true,
            scale: 2.0,
            fps: 20,
        };
        assert_eq!(
            run(&[
                "--light",
                "--demo-frames",
                "out",
                "--fps",
                "20",
                "--scale",
                "2"
            ]),
            Ok(want.clone())
        );
        assert_eq!(
            run(&[
                "--fps",
                "20",
                "--scale",
                "2",
                "--demo-frames",
                "out",
                "--light"
            ]),
            Ok(want)
        );
        assert_eq!(
            run(&["--screenshot", "a.png"]),
            Ok(Command::Screenshot {
                file: "a.png".into(),
                light: false,
                scale: 2.0
            })
        );
    }

    #[test]
    fn bad_input_is_an_error() {
        assert!(run(&["--selftest"]).is_err());
        assert!(run(&["--scale", "40", "--screenshot", "a.png"]).is_err());
        assert!(run(&["--fps", "0"]).is_err());
        assert!(run(&["--frobnicate"]).is_err());
    }
}
