//! The commands you can type, and what they do

use core::fmt::Write;

use defmt::info;
use heapless::String;
use xiao_board::stepper::motion::{MAX_RPM, degrees_to_steps};
use xiao_board::stepper::status::State;
use xiao_board::stepper::{Direction, STEPS_PER_TURN};
use xiao_board::usb::{Disconnected, LineReader, Serial, send};

use crate::motor::{self, Command, QUEUE, STATUS};

const HELP: &str = "\
Commands (angles in degrees, + is clockwise):
  move <deg>    turn by an angle, e.g. move 90, move -45
  turn <n>      turn n full turns, e.g. turn 2, turn -1
  goto <deg>    go to an angle from home, the short way round
  home          go back to home (0)
  sethome       make the current position home
  speed [rpm]   show or set the speed, 1-15 RPM
  stop          stop now, and forget queued moves
  off           switch the coils off (cool, turns by hand)
  where         position and state
Moves queue up, so you can type several in a row.
";

/// Read and run commands until the terminal disconnects
pub async fn run(serial: &mut Serial<'_>) -> Result<(), Disconnected> {
    send(serial, "\nXIAO STM32C5 stepper. Type 'help'.\n> ").await?;

    let mut reader = LineReader::new();
    // The speed for new moves. Kept here, and sent along with each move,
    // so changing it doesn't affect moves already queued.
    let mut rpm = MAX_RPM;

    loop {
        let line = reader.read_line(serial).await?;
        if line == "help" {
            // Fixed text: send it as it is, no buffer needed
            send(serial, HELP).await?;
        } else if !line.is_empty() {
            info!("Command: {}", line);
            // Replies with numbers in them are built here first. They're
            // all short; the longest is `where`, at about 90 characters.
            let mut reply: String<128> = String::new();
            run_command(line, &mut rpm, &mut reply);
            send(serial, &reply).await?;
        }
        send(serial, "> ").await?;
    }
}

/// Run one command, writing anything to say into `reply`
fn run_command(line: &str, rpm: &mut f32, reply: &mut String<128>) {
    let mut words = line.split_whitespace();
    let command = words.next().unwrap_or("");
    let number = words.next().map(str::parse::<f32>);

    match (command, number) {
        ("move", Some(Ok(degrees))) => queue(
            Command::MoveBy {
                steps: degrees_to_steps(degrees),
                rpm: *rpm,
            },
            reply,
        ),
        ("turn", Some(Ok(turns))) => queue(
            Command::MoveBy {
                steps: (turns * STEPS_PER_TURN as f32) as i32,
                rpm: *rpm,
            },
            reply,
        ),
        ("goto", Some(Ok(degrees))) => queue(Command::GoTo { degrees, rpm: *rpm }, reply),
        ("home", None) => queue(
            Command::GoTo {
                degrees: 0.0,
                rpm: *rpm,
            },
            reply,
        ),
        ("sethome", None) => queue(Command::SetHome, reply),
        ("off", None) => queue(Command::Release, reply),

        ("stop", None) => {
            motor::stop();
            reply.push_str("Stopping\n").unwrap();
        }

        ("speed", None) => writeln!(reply, "Speed {:.1} RPM", *rpm).unwrap(),
        ("speed", Some(Ok(new))) if (1.0..=MAX_RPM).contains(&new) => {
            *rpm = new;
            writeln!(reply, "Speed {:.1} RPM for new moves", new).unwrap();
        }
        ("speed", Some(_)) => writeln!(reply, "Speed must be 1 to {:.0} RPM", MAX_RPM).unwrap(),

        ("where", None) => describe(reply),

        _ => writeln!(reply, "Didn't understand '{}'. Type 'help'.", line).unwrap(),
    }
}

/// Add a command to the motor's queue, unless it's full
fn queue(command: Command, reply: &mut String<128>) {
    if QUEUE.try_send(command).is_err() {
        reply
            .push_str("Queue full: wait, or 'stop' to clear it\n")
            .unwrap();
    }
}

/// Where the shaft is and what it's doing
fn describe(reply: &mut String<128>) {
    let status = STATUS.snapshot();
    let state = match status.state {
        State::Moving(Direction::Clockwise) => "moving clockwise",
        State::Moving(Direction::CounterClockwise) => "moving counter-clockwise",
        State::Holding => "holding",
        State::Off => "off (coils released)",
    };
    writeln!(
        reply,
        "At {:.1} deg (step {}, {:+.2} turns from home), {}, {} queued",
        status.degrees(),
        status.position,
        status.position as f32 / STEPS_PER_TURN as f32,
        state,
        QUEUE.len(),
    )
    .unwrap();
}
