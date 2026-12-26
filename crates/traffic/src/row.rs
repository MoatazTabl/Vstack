//! What Vstack and the helper on Linux say to each other: a byte is a question, and the answer a number of rows.

use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

/// systemd starts a helper for each program that connects to this. See `packaging/vstack-traffic.socket`.
const SOCKET: &str = "/run/vstack-traffic.sock";
/// It only takes some milliseconds, so then something is wrong.
const PATIENCE: Duration = Duration::from_secs(3);
/// More can't be in the kernel's table.
const MOST: u64 = 1 << 20;

/// What a socket carried since the last question.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    /// The kernel's number for it, which `sock_diag` tells too.
    pub socket: u64,
    /// The number of its control group, which is also that of the folder.
    pub group: u64,
    pub user: u64,
    pub down: u64,
    pub up: u64,
}

impl Row {
    const SIZE: usize = 40;

    fn write(&self, to: &mut Vec<u8>) {
        for number in [self.socket, self.group, self.user, self.down, self.up] {
            to.extend(number.to_ne_bytes());
        }
    }

    fn read(bytes: &[u8; Self::SIZE]) -> Self {
        let number = |at: usize| u64::from_ne_bytes(std::array::from_fn(|byte| bytes[at * 8 + byte]));
        Self { socket: number(0), group: number(1), user: number(2), down: number(3), up: number(4) }
    }
}

/// Whether `asking` may know what `user` does: only the system and themselves, not other people.
fn may_know(asking: u64, user: u64) -> bool {
    user == asking || !(1000..60_000).contains(&user)
}

/// Until the other side ends.
pub fn answer(
    stream: &mut (impl Read + Write),
    asking: u64,
    mut take: impl FnMut() -> io::Result<Vec<Row>>,
) -> io::Result<()> {
    let mut question = [0];
    loop {
        stream.read_exact(&mut question)?;
        let mut rows = take()?;
        rows.retain(|row| may_know(asking, row.user));
        let mut answer = (rows.len() as u64).to_ne_bytes().to_vec();
        rows.iter().for_each(|row| row.write(&mut answer));
        stream.write_all(&answer)?;
    }
}

/// Vstack's side. The helper ends when this is dropped.
pub struct Helper(UnixStream);

impl Helper {
    /// An error if the package that has the helper isn't installed.
    pub fn start() -> io::Result<Self> {
        let stream = UnixStream::connect(SOCKET)?;
        stream.set_read_timeout(Some(PATIENCE))?;
        stream.set_write_timeout(Some(PATIENCE))?;
        Ok(Self(stream))
    }

    /// After an error it is of no use any more.
    pub fn read(&mut self) -> io::Result<Vec<Row>> {
        ask(&mut self.0)
    }
}

fn ask(stream: &mut (impl Read + Write)) -> io::Result<Vec<Row>> {
    stream.write_all(b"\n")?;
    let mut count = [0; 8];
    stream.read_exact(&mut count)?;
    let count = u64::from_ne_bytes(count);
    if count > MOST {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut rows = vec![0; count as usize * Row::SIZE];
    stream.read_exact(&mut rows)?;
    Ok(rows.as_chunks().0.iter().map(Row::read).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_arrive_without_those_of_other_people() {
        let row = |user| Row { socket: user + 7, group: 3, user, down: u64::MAX, up: 5 };
        let (mut ours, mut theirs) = UnixStream::pair().unwrap();
        let helper = std::thread::spawn(move || {
            answer(&mut theirs, 1000, || Ok([0, 1000, 1001, 65534].map(row).to_vec()))
        });
        for _ in 0..2 {
            assert_eq!(ask(&mut ours).unwrap(), [0, 1000, 65534].map(row));
        }
        drop(ours);
        assert_eq!(helper.join().unwrap().unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
    }
}
