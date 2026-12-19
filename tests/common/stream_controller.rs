use anyhow::bail;
use nix::libc::EAGAIN;
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

pub struct StreamController {
    reader: BufReader<UnixStream>,
}

impl StreamController {
    pub fn new(stream: UnixStream) -> anyhow::Result<Self> {
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        stream.set_write_timeout(Some(Duration::from_secs(2)))?;
        Ok(Self {
            reader: BufReader::new(stream),
        })
    }

    pub fn write(&mut self, buf: &[u8]) -> anyhow::Result<()> {
        self.reader
            .get_mut()
            .write_all(buf)
            .map_err(|err| anyhow::anyhow!("{err:?}"))
    }

    pub fn write_json(&mut self, value: &Value) -> anyhow::Result<()> {
        self.write(&value.to_string().into_bytes())?;
        self.write(b"\n")
    }

    pub fn assert_done(&mut self) -> anyhow::Result<()> {
        let mut reply = String::new();
        self.reader.read_line(&mut reply)?;
        if !reply.is_empty() {
            bail!("There was more data: {reply}");
        }
        Ok(())
    }

    pub fn assert_read(&mut self, expected: &str) -> anyhow::Result<()> {
        if expected.chars().any(|char| !char.is_ascii()) {
            bail!("must be ascii");
        }

        let mut arr = vec![0; expected.len()];
        match self.reader.read_exact(&mut arr) {
            Ok(()) => {
                assert_eq!(expected, String::from_utf8(arr)?);
                Ok(())
            }
            Err(err) => {
                if err.raw_os_error() == Some(EAGAIN) {
                    println!("Timeout. Data received: {:?}", String::from_utf8(arr));
                    bail!("Timeout. Expected: {expected:?}");
                } else {
                    Err(err)?
                }
            }
        }
    }
}
