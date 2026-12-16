//! Ham PCM ses çıkışı (48 kHz, 16 bit, stereo): Windows'ta `waveOut`, Linux'ta `pacat` / `aplay`
//! (zil sesindeki gibi sistem programları; derlemede ses kütüphanesi gerekmez).
//!
//! Çağıran veriyi gerçek hızda, az bir payla verir (bkz. `oynatici`); burada uzun kuyruk birikmez.

pub const RATE: u32 = 48_000;
/// Bir örnek çiftinin (sol + sağ) bayt sayısı
pub const FRAME_BYTES: usize = 4;

#[cfg(not(windows))]
pub use unix::Cikis;
#[cfg(windows)]
pub use win::Cikis;

#[cfg(windows)]
mod win {
    use std::collections::VecDeque;
    use std::mem::{size_of, zeroed};
    use std::ptr::{addr_of, null_mut};

    use windows_sys::Win32::Media::Audio::*;

    use super::{FRAME_BYTES, RATE};

    const DONE: u32 = 1; // WHDR_DONE
    const DEFAULT_DEVICE: u32 = u32::MAX; // WAVE_MAPPER
    const HDR: u32 = size_of::<WAVEHDR>() as u32;

    pub struct Cikis {
        dev: HWAVEOUT,
        /// Aygıtın çaldığı tamponlar; başlık ve veri çalma bitene kadar yerinde kalmalıdır.
        queue: VecDeque<(*mut WAVEHDR, Vec<u8>)>,
    }

    impl Cikis {
        pub fn ac() -> Result<Cikis, String> {
            let fmt = WAVEFORMATEX {
                wFormatTag: 1, // PCM
                nChannels: 2,
                nSamplesPerSec: RATE,
                nAvgBytesPerSec: RATE * FRAME_BYTES as u32,
                nBlockAlign: FRAME_BYTES as u16,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            let mut dev: HWAVEOUT = unsafe { zeroed() };
            let err = unsafe { waveOutOpen(&mut dev, DEFAULT_DEVICE, &fmt, 0, 0, 0) };
            if err != 0 {
                return Err(format!("waveOut {err}"));
            }
            Ok(Cikis { dev, queue: VecDeque::new() })
        }

        /// Çalınmış (ya da `all` ile tüm) tamponları bırakır.
        fn free(&mut self, all: bool) {
            while let Some(&(h, _)) = self.queue.front() {
                let done = unsafe { addr_of!((*h).dwFlags).read_unaligned() } & DONE != 0;
                if !done && !all {
                    break;
                }
                unsafe {
                    waveOutUnprepareHeader(self.dev, h, HDR);
                    drop(Box::from_raw(h));
                }
                self.queue.pop_front();
            }
        }

        pub fn yaz(&mut self, pcm: &[u8]) -> Result<(), String> {
            self.free(false);
            let mut data = pcm.to_vec();
            let h = Box::into_raw(Box::new(WAVEHDR {
                lpData: data.as_mut_ptr(),
                dwBufferLength: data.len() as u32,
                dwBytesRecorded: 0,
                dwUser: 0,
                dwFlags: 0,
                dwLoops: 0,
                lpNext: null_mut(),
                reserved: 0,
            }));
            let err = unsafe {
                match waveOutPrepareHeader(self.dev, h, HDR) {
                    0 => waveOutWrite(self.dev, h, HDR),
                    e => e,
                }
            };
            if err != 0 {
                unsafe {
                    waveOutUnprepareHeader(self.dev, h, HDR);
                    drop(Box::from_raw(h));
                }
                return Err(format!("waveOut {err}"));
            }
            self.queue.push_back((h, data));
            Ok(())
        }
    }

    impl Drop for Cikis {
        fn drop(&mut self) {
            // Sıfırlama tüm tamponları hemen bırakır; ses anında susar.
            unsafe { waveOutReset(self.dev) };
            self.free(true);
            unsafe { waveOutClose(self.dev) };
        }
    }
}

#[cfg(not(windows))]
mod unix {
    use std::io::Write;
    use std::process::{Child, ChildStdin, Command, Stdio};

    /// Sırayla denenen programlar (ham veriyi stdin'den okurlar; hız `RATE` ile aynı olmalı).
    const PLAYERS: [(&str, &[&str]); 2] = [
        (
            "pacat",
            &["--playback", "--raw", "--format=s16le", "--rate=48000", "--channels=2", "--latency-msec=80", "--client-name=KilitX"],
        ),
        ("aplay", &["-q", "-t", "raw", "-f", "S16_LE", "-r", "48000", "-c", "2", "--buffer-time=150000"]),
    ];

    pub struct Cikis {
        child: Option<(Child, ChildStdin)>,
        /// Sıradaki denenecek program
        next: usize,
    }

    impl Cikis {
        pub fn ac() -> Result<Cikis, String> {
            let mut c = Cikis { child: None, next: 0 };
            c.spawn()?;
            Ok(c)
        }

        fn close(&mut self) {
            if let Some((mut child, stdin)) = self.child.take() {
                drop(stdin);
                let _ = child.kill();
                let _ = child.wait();
            }
        }

        fn spawn(&mut self) -> Result<(), String> {
            self.close();
            while let Some((cmd, args)) = PLAYERS.get(self.next) {
                self.next += 1;
                let r = Command::new(cmd).args(*args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
                if let Ok(mut child) = r {
                    if let Some(stdin) = child.stdin.take() {
                        self.child = Some((child, stdin));
                        return Ok(());
                    }
                }
            }
            Err(kilitx_common::tr!("Ses çalıcı bulunamadı (pacat ya da aplay gerekir)").into())
        }

        pub fn yaz(&mut self, pcm: &[u8]) -> Result<(), String> {
            loop {
                if let Some((_, stdin)) = &mut self.child {
                    if stdin.write_all(pcm).and_then(|_| stdin.flush()).is_ok() {
                        return Ok(());
                    }
                }
                // Program açıldı ama ses sunucusuna bağlanamadı: sıradaki denenir.
                self.spawn()?;
            }
        }
    }

    impl Drop for Cikis {
        fn drop(&mut self) {
            self.close();
        }
    }
}
