//! The link to ad150's window on Linux, which is another program than the blocker. It is a socket in
//! ad150's folder, so only this user can open it. The window is told totals, never sites.

use serde_json::{Map, Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    time::Duration,
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

fn socket_path(dir: &Path) -> PathBuf {
    dir.join("app.sock")
}

/// What the window may ask for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    /// How the blocker is doing.
    Status,
    /// Fetch every filter list now.
    UpdateLists,
    /// Go by `lists.json` as it is now.
    ChooseLists,
    /// End the blocker. systemd would start it again, so with systemd the window stops the service.
    Quit,
}

impl Ask {
    const ALL: [Self; 4] = [Self::Status, Self::UpdateLists, Self::ChooseLists, Self::Quit];

    fn word(self) -> &'static str {
        match self {
            Self::Status => "status",
            Self::UpdateLists => "update lists",
            Self::ChooseLists => "choose lists",
            Self::Quit => "quit",
        }
    }
}

/// Asks the blocker whose files are in `dir`. Fails if none is running there. The window's side.
pub fn ask(dir: &Path, ask: Ask) -> io::Result<Value> {
    // It answers at once, or it is not well.
    const PATIENCE: Option<Duration> = Some(Duration::from_secs(2));
    let mut stream = UnixStream::connect(socket_path(dir))?;
    stream.set_read_timeout(PATIENCE)?;
    stream.set_write_timeout(PATIENCE)?;
    stream.write_all(format!("{}\n", json!({"ask": ask.word()})).as_bytes())?;
    let mut answer = String::new();
    BufReader::new(stream).read_line(&mut answer)?;
    Ok(serde_json::from_str(&answer)?)
}

const KEPT: usize = 30;

/// A day where this computer is, as the number of days since 1970.
type Day = u64;

fn today() -> Day {
    // SAFETY: each is somewhere to write one time, and `localtime_r` keeps nothing of its own.
    let (now, offset) = unsafe {
        let (now, mut local) = (libc::time(std::ptr::null_mut()), std::mem::zeroed::<libc::tm>());
        libc::localtime_r(&now, &mut local);
        (now, local.tm_gmtoff)
    };
    (now + offset).max(0) as u64 / (24 * 60 * 60)
}

/// How many there were on each day. Numbers only.
#[derive(Default, Debug, PartialEq)]
struct Counts {
    days: BTreeMap<Day, u64>,
    /// The blocker counts from its own start, so only what it adds is new.
    last_total: u64,
}

impl Counts {
    /// Returns whether there was anything new.
    fn record(&mut self, total: u64, today: Day) -> bool {
        let new = total.saturating_sub(self.last_total);
        self.last_total = total;
        if new == 0 {
            return false;
        }
        *self.days.entry(today).or_default() += new;
        while self.days.len() > KEPT {
            self.days.pop_first();
        }
        true
    }

    /// Over so many days, ending today.
    fn sum(&self, days: u64, today: Day) -> u64 {
        self.days.range(today.saturating_sub(days - 1)..=today).map(|(_, count)| count).sum()
    }

    fn save(&self) -> Value {
        let days = self.days.iter().map(|(day, count)| (day.to_string(), Value::from(*count)));
        days.collect::<Map<_, _>>().into()
    }

    fn read(saved: &Value) -> Self {
        let days = saved.as_object().into_iter().flatten();
        let days = days.filter_map(|(day, count)| Some((day.parse().ok()?, count.as_u64()?))).collect();
        Self { days, last_total: 0 }
    }
}

/// Requests blocked and cookie banners handled, by the day, in `history.json`.
struct History {
    file: PathBuf,
    blocked: Counts,
    banners: Counts,
}

impl History {
    fn open(dir: &Path) -> Self {
        let file = dir.join("history.json");
        let saved = fs::read_to_string(&file).ok().and_then(|text| serde_json::from_str(&text).ok());
        let saved: Value = saved.unwrap_or_default();
        Self { file, blocked: Counts::read(&saved["blocked"]), banners: Counts::read(&saved["banners"]) }
    }

    /// Takes in the blocker's totals, and returns today's and the last seven days'.
    fn record(&mut self, status: &Value, today: Day) -> (Value, Value) {
        let total = |name: &str| status[name].as_u64().unwrap_or(0);
        let blocked = self.blocked.record(total("blocked"), today);
        let banners = self.banners.record(total("banners"), today);
        if blocked || banners {
            let saved = json!({"blocked": self.blocked.save(), "banners": self.banners.save()});
            // Swapped in whole. If it cannot be written, the counts are only lost when ad150 ends.
            let partial = self.file.with_extension("partial");
            let _ = fs::write(&partial, saved.to_string()).and_then(|()| fs::rename(partial, &self.file));
        }
        self.sums(today)
    }

    /// Today's, and the last seven days'.
    fn sums(&self, today: Day) -> (Value, Value) {
        let over = |days| json!({"blocked": self.blocked.sum(days, today), "banners": self.banners.sum(days, today)});
        (over(1), over(7))
    }
}

/// What was counted so far, for when no blocker is running to ask: `today` and `week`, as in its status.
pub fn counted(dir: &Path) -> Value {
    let (today, week) = History::open(dir).sums(today());
    json!({"today": today, "week": week})
}

#[cfg(feature = "decrypting")]
pub use blocker::serve;

#[cfg(feature = "decrypting")]
mod blocker {
    use super::{Ask, History, VERSION, socket_path, today};
    use crate::local::Local;
    use serde_json::{Value, json};
    use std::{
        fs, io,
        path::Path,
        sync::{Arc, Mutex},
        time::Duration,
    };
    use tokio::{
        io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
        net::{UnixListener, UnixStream},
    };

    struct Desk {
        local: Arc<Local>,
        history: Mutex<History>,
    }

    impl Desk {
        fn status(&self) -> Value {
            let mut status = self.local.status();
            let (today, week) = self.history.lock().unwrap().record(&status, today());
            status["today"] = today;
            status["week"] = week;
            status["paired"] = json!(self.local.paired());
            status["version"] = json!(VERSION);
            status
        }

        fn answer(self: &Arc<Self>, question: &Value) -> Value {
            match Ask::ALL.into_iter().find(|ask| question["ask"] == ask.word()) {
                Some(Ask::Status) => return self.status(),
                Some(Ask::UpdateLists) => self.local.update_lists(),
                Some(Ask::ChooseLists) => {
                    // Reading the lists anew takes a second or so. The window does not wait for it.
                    let desk = self.clone();
                    tokio::task::spawn_blocking(move || desk.local.choose_lists());
                }
                Some(Ask::Quit) => {
                    self.status();
                    // After the answer has gone out.
                    tokio::spawn(async {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        std::process::exit(0);
                    });
                }
                None => return json!({"error": "unknown"}),
            }
            json!({})
        }

        async fn talk(self: Arc<Self>, stream: UnixStream) -> io::Result<()> {
            let (read, mut write) = stream.into_split();
            let mut lines = BufReader::new(read).lines();
            while let Some(line) = lines.next_line().await? {
                let answer = self.answer(&serde_json::from_str(&line)?);
                write.write_all(format!("{answer}\n").as_bytes()).await?;
            }
            Ok(())
        }
    }

    /// Answers the window for as long as the blocker runs. Only the one copy that has the control
    /// link in `dir` may call this, as it takes the socket over.
    pub async fn serve(dir: &Path, local: Arc<Local>) -> io::Result<()> {
        let path = socket_path(dir);
        match fs::remove_file(&path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        let listener = UnixListener::bind(path)?;
        let desk = Arc::new(Desk { local, history: Mutex::new(History::open(dir)) });
        let counting = desk.clone();
        // With no window open, nobody asks. The counts are still kept by the day.
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(60)).await;
                counting.status();
            }
        });
        loop {
            match listener.accept().await {
                Ok((stream, _)) => drop(tokio::spawn(desk.clone().talk(stream))),
                Err(_) => tokio::task::yield_now().await,
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::{
            super::{Counts, KEPT, counted},
            *,
        };

        #[test]
        fn counts_by_the_day_across_restarts_of_the_blocker() {
            let mut counts = Counts::default();
            assert!(counts.record(5, 100));
            assert!(!counts.record(5, 100));
            counts.record(7, 101);
            let mut counts = Counts::read(&counts.save());
            counts.record(3, 101);
            assert_eq!((counts.sum(1, 101), counts.sum(7, 101)), (5, 10));
            assert_eq!((counts.sum(7, 106), counts.sum(7, 107)), (10, 5));
            assert_eq!(Counts::read(&Value::Null), Counts::default());
        }

        #[test]
        fn forgets_what_is_old() {
            let mut counts = Counts::default();
            for day in 0..100 {
                counts.record(day + 1, day);
            }
            assert_eq!(counts.days.len(), KEPT);
            assert_eq!(counts.sum(100, 99), KEPT as u64);
        }

        #[test]
        fn keeps_its_counts_in_a_file() {
            let dir = std::env::temp_dir().join(format!("ad150-desk-{}", std::process::id()));
            fs::create_dir(&dir).unwrap();
            let mut history = History::open(&dir);
            let (today, week) = history.record(&json!({"blocked": 4, "banners": 1}), 200);
            assert_eq!((today, week.clone()), (week, json!({"blocked": 4, "banners": 1})));
            // The blocker started again, and counts from nothing.
            let mut history = History::open(&dir);
            let (today, week) = history.record(&json!({"blocked": 2, "banners": 0}), 201);
            assert_eq!(today, json!({"blocked": 2, "banners": 0}));
            assert_eq!(week, json!({"blocked": 6, "banners": 1}));
            assert_eq!(counted(&dir)["week"], json!({"blocked": 0, "banners": 0}));
            fs::remove_dir_all(dir).unwrap();
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn answers_the_window() {
            use crate::{
                events::Events,
                filter::{List, ListKind},
                local::Options,
            };
            let dir = std::env::temp_dir().join(format!("ad150-desk-link-{}", std::process::id()));
            assert!(super::super::ask(&dir, Ask::Status).is_err());
            let lists = vec![List { text: "||ads.test^".into(), kind: ListKind::Ordinary }];
            let options = Options { lists, ..Options::default() };
            let local = Arc::new(Local::start(&dir, options, Events::default()).await.unwrap());
            let serving = tokio::spawn({
                let dir = dir.clone();
                async move { serve(&dir, local).await }
            });
            let ask = |ask| {
                let dir = dir.clone();
                async move {
                    for _ in 0..100 {
                        let dir = dir.clone();
                        let asked = tokio::task::spawn_blocking(move || super::super::ask(&dir, ask));
                        if let Ok(answer) = asked.await.unwrap() {
                            return answer;
                        }
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                    panic!("no answer")
                }
            };
            let status = ask(Ask::Status).await;
            assert_eq!(status["today"], json!({"blocked": 0, "banners": 0}));
            assert_eq!((&status["paired"], &status["version"]), (&json!([]), &json!(VERSION)));
            assert_eq!(ask(Ask::UpdateLists).await, json!({}));
            assert_eq!(ask(Ask::ChooseLists).await, json!({}));
            serving.abort();
            fs::remove_dir_all(dir).unwrap();
        }

        #[test]
        fn knows_what_day_it_is() {
            // 1 January 2026.
            assert!(today() > 20_453);
        }
    }
}
