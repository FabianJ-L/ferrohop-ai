//! Many games at once, for a neural network to learn from.

mod generate;
mod random;

use std::sync::Arc;

use ferrohop_game::{Game, STEPS, bot, vision};
use ferrohop_level::{Level, decode_level_string, encode_level_string, read_levels};
use numpy::{PyReadonlyArray1, PyReadwriteArray1, PyReadwriteArray2};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use rayon::prelude::*;

use generate::Part;
use random::Random;

/// Decisions per second, the same as for the bot.
pub const RATE: u32 = 60;
const STEPS_PER_DECISION: u32 = STEPS / RATE;
/// A copy of the game is kept this often, to go back to.
const KEEP_EVERY: u32 = 20;
const KEEP: usize = 6;

/// The numbers behind the reward. Every decision survived is worth a little.
const ALIVE: f32 = 0.01;
const PRESS: f32 = -0.001;
const DEATH: f32 = -1.0;
const FINISH: f32 = 1.0;

struct Slot {
    game: Game,
    level: usize,
    held: bool,
    /// Whether this attempt began at the start of the level.
    whole: bool,
    inputs: Vec<bool>,
    kept: Vec<Game>,
    decisions: u32,
    random: Random,
    over: bool,
}

/// A finished attempt.
#[pyclass(get_all, frozen)]
struct Attempt {
    slot: usize,
    level: usize,
    progress: f32,
    finished: bool,
    whole: bool,
    seconds: f32,
    /// How long the button was up, down, up ... in sixtieths of a second.
    runs: Vec<u32>,
}

#[pyclass]
struct Arena {
    slots: Vec<Slot>,
    levels: Vec<Arc<Game>>,
    /// Chance to go on a bit before the last crash instead of from the start.
    #[pyo3(get, set)]
    back: f32,
    /// Keep the inputs of every attempt.
    record: bool,
    /// Play every level once, one per slot, and stop.
    once: bool,
}

fn parse(text: &str) -> PyResult<Level> {
    let raw = decode_level_string(text).map_err(|e| PyValueError::new_err(e.to_string()))?;
    Ok(Level::parse(&raw))
}

fn load(levels: Vec<String>) -> PyResult<Vec<Arc<Game>>> {
    if levels.is_empty() {
        return Err(PyValueError::new_err("no levels"));
    }
    levels
        .par_iter()
        .map(|text| Ok(Arc::new(Game::new(&parse(text)?))))
        .collect()
}

impl Slot {
    fn restart(&mut self, levels: &[Arc<Game>], back: f32) {
        self.decisions = 0;
        self.inputs.clear();
        self.held = false;
        self.over = false;
        let dead = self.game.dead();
        if dead && self.kept.len() > 2 && self.random.chance(back) {
            // The newest copy may already be doomed.
            let i = self.random.int(0, self.kept.len() as i32 - 2) as usize;
            self.kept.truncate(i + 1);
            self.game = self.kept[i].clone();
            self.whole = false;
            return;
        }
        self.kept.clear();
        self.level = self.random.int(0, levels.len() as i32 - 1) as usize;
        self.game = (*levels[self.level]).clone();
        self.whole = true;
    }

    fn play(&mut self, hold: bool, record: bool, keep: bool) -> f32 {
        let mut reward = ALIVE;
        if hold && !self.held {
            self.game.press();
            reward += PRESS;
        }
        self.held = hold;
        for _ in 0..STEPS_PER_DECISION {
            self.game.step(hold);
        }
        self.game.events.clear();
        if record {
            self.inputs.push(hold);
        }
        self.decisions += 1;
        if self.game.dead() {
            reward = DEATH;
        } else if self.game.finished {
            reward = FINISH;
        } else if keep && self.decisions.is_multiple_of(KEEP_EVERY) {
            if self.kept.len() == KEEP {
                self.kept.remove(0);
            }
            self.kept.push(self.game.clone());
        }
        reward
    }

    fn look(&self, picture: &mut [u8], numbers: &mut [f32]) {
        vision::picture(&self.game.env, &self.game.player, picture);
        vision::numbers(
            &self.game.player,
            self.game.dual.as_ref(),
            self.held,
            numbers,
        );
    }

    fn report(&self, slot: usize) -> Attempt {
        let mut runs = Vec::new();
        let mut last = None;
        for &held in &self.inputs {
            if last.is_none() && held {
                runs.push(0);
            }
            match runs.last_mut() {
                Some(n) if last == Some(held) => *n += 1,
                _ => runs.push(1),
            }
            last = Some(held);
        }
        Attempt {
            slot,
            level: self.level,
            progress: if self.game.finished {
                1.0
            } else {
                self.game.progress()
            },
            finished: self.game.finished,
            whole: self.whole,
            seconds: self.game.time as f32,
            runs,
        }
    }
}

#[pymethods]
impl Arena {
    /// `once`: slot number i plays level number i one single time.
    #[new]
    #[pyo3(signature = (count, levels, seed=0, back=0.0, record=false, once=false))]
    fn new(
        py: Python<'_>,
        count: usize,
        levels: Vec<String>,
        seed: u64,
        back: f32,
        record: bool,
        once: bool,
    ) -> PyResult<Self> {
        let levels = py.detach(|| load(levels))?;
        let slots = (0..count)
            .map(|i| {
                let mut random = Random::new(seed ^ (i as u64 + 1).wrapping_mul(0x5851_F42D));
                let any = random.int(0, levels.len() as i32 - 1) as usize;
                let level = if once { i % levels.len() } else { any };
                Slot {
                    game: (*levels[level]).clone(),
                    level,
                    held: false,
                    whole: true,
                    inputs: Vec::new(),
                    kept: Vec::new(),
                    decisions: 0,
                    random,
                    over: false,
                }
            })
            .collect();
        Ok(Self {
            slots,
            levels,
            back,
            record,
            once,
        })
    }

    /// Exchanges the levels. Running attempts are played to their end.
    fn set_levels(&mut self, py: Python<'_>, levels: Vec<String>) -> PyResult<()> {
        self.levels = py.detach(|| load(levels))?;
        for slot in &mut self.slots {
            slot.kept.clear();
        }
        Ok(())
    }

    /// Writes what every player sees.
    fn look(
        &self,
        py: Python<'_>,
        mut pictures: PyReadwriteArray2<'_, u8>,
        mut numbers: PyReadwriteArray2<'_, f32>,
    ) -> PyResult<()> {
        let pictures = pictures.as_slice_mut()?;
        let numbers = numbers.as_slice_mut()?;
        self.check(pictures.len(), numbers.len())?;
        py.detach(|| {
            self.slots
                .par_iter()
                .zip(pictures.par_chunks_mut(vision::PICTURE))
                .zip(numbers.par_chunks_mut(vision::NUMBERS))
                .with_min_len(16)
                .for_each(|((slot, picture), numbers)| slot.look(picture, numbers));
        });
        Ok(())
    }

    /// Plays one decision everywhere and writes the next pictures. Returns the
    /// attempts that ended. Those start again right away, unless `once` is set.
    #[allow(clippy::too_many_arguments)]
    fn step(
        &mut self,
        py: Python<'_>,
        hold: PyReadonlyArray1<'_, u8>,
        mut pictures: PyReadwriteArray2<'_, u8>,
        mut numbers: PyReadwriteArray2<'_, f32>,
        mut rewards: PyReadwriteArray1<'_, f32>,
        mut done: PyReadwriteArray1<'_, u8>,
    ) -> PyResult<Vec<Attempt>> {
        let hold = hold.as_slice()?;
        let pictures = pictures.as_slice_mut()?;
        let numbers = numbers.as_slice_mut()?;
        let (rewards, done) = (rewards.as_slice_mut()?, done.as_slice_mut()?);
        self.check(pictures.len(), numbers.len())?;
        let count = self.slots.len();
        if [hold.len(), rewards.len(), done.len()] != [count; 3] {
            return Err(PyValueError::new_err(
                "arrays do not fit the number of players",
            ));
        }
        let (levels, back) = (&self.levels, self.back);
        let (record, once) = (self.record, self.once);
        let slots = &mut self.slots;
        Ok(py.detach(|| {
            slots
                .par_iter_mut()
                .enumerate()
                .zip(pictures.par_chunks_mut(vision::PICTURE))
                .zip(numbers.par_chunks_mut(vision::NUMBERS))
                .zip(rewards.par_iter_mut().zip(done.par_iter_mut()))
                .with_min_len(16)
                .filter_map(|((((i, slot), picture), numbers), (reward, done))| {
                    if slot.over {
                        (*reward, *done) = (0.0, 1);
                        return None;
                    }
                    *reward = slot.play(hold[i] != 0, record, back > 0.0);
                    let over = slot.game.dead() || slot.game.finished;
                    *done = u8::from(over);
                    let attempt = over.then(|| slot.report(i));
                    if over && once {
                        slot.over = true;
                    } else if over {
                        slot.restart(levels, back);
                    }
                    slot.look(picture, numbers);
                    attempt
                })
                .collect()
        }))
    }

    /// How many attempts are still running (only useful with `once`).
    fn running(&self) -> usize {
        self.slots.iter().filter(|s| !s.over).count()
    }
}

impl Arena {
    fn check(&self, pictures: usize, numbers: usize) -> PyResult<()> {
        let n = self.slots.len();
        if (pictures, numbers) == (n * vision::PICTURE, n * vision::NUMBERS) {
            return Ok(());
        }
        Err(PyValueError::new_err(
            "arrays do not fit the number of players",
        ))
    }
}

/// Builds levels the bot can beat. `modes` is made of the letters c, s, b, u, w.
/// Returns the levels and how many had to be thrown away.
#[pyfunction]
#[pyo3(signature = (count, seed, hard, modes="cs", parts=3))]
fn generate_levels(
    py: Python<'_>,
    count: usize,
    seed: u64,
    hard: f32,
    modes: &str,
    parts: usize,
) -> PyResult<(Vec<String>, usize)> {
    let modes: Option<Vec<Part>> = modes.chars().map(Part::from_letter).collect();
    let modes = modes
        .filter(|m| !m.is_empty())
        .ok_or(PyValueError::new_err("unknown mode"))?;
    let found = py.detach(|| {
        (0..count)
            .into_par_iter()
            .map(|i| {
                let mut random = Random::new(seed ^ (i as u64).wrapping_mul(0x2545_F491_4F6C_DD1D));
                for tries in 0..200 {
                    let text = generate::level(random.next(), hard, &modes, parts);
                    if bot::solve(&Level::parse(&text), 80).finished {
                        return (Some(encode_level_string(&text)), tries);
                    }
                }
                (None, 200)
            })
            .collect::<Vec<_>>()
    });
    let failed = found.iter().map(|f| f.1).sum();
    Ok((found.into_iter().filter_map(|f| f.0).collect(), failed))
}

/// Reads the first level of a file in any format ferrohop knows.
#[pyfunction]
fn read_level(path: &str) -> PyResult<String> {
    let bytes = std::fs::read(path)?;
    let levels = read_levels(&bytes).map_err(|e| PyValueError::new_err(e.to_string()))?;
    let first = levels
        .into_iter()
        .next()
        .ok_or(PyValueError::new_err("no level inside"))?;
    Ok(first.data)
}

/// Lets the bot play: how far it got and what it pressed.
#[pyfunction]
#[pyo3(signature = (level, width=400))]
fn solve(py: Python<'_>, level: &str, width: usize) -> PyResult<(f32, Vec<u8>)> {
    let level = parse(level)?;
    let report = py.detach(|| bot::solve(&level, width));
    Ok((
        report.progress,
        report.inputs.into_iter().map(u8::from).collect(),
    ))
}

#[pymodule]
fn core(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add("CHANNELS", vision::CHANNELS)?;
    m.add("ROWS", vision::ROWS)?;
    m.add("COLUMNS", vision::COLUMNS)?;
    m.add("PICTURE", vision::PICTURE)?;
    m.add("NUMBERS", vision::NUMBERS)?;
    m.add("RATE", RATE)?;
    m.add_class::<Arena>()?;
    m.add_class::<Attempt>()?;
    m.add_function(wrap_pyfunction!(generate_levels, m)?)?;
    m.add_function(wrap_pyfunction!(read_level, m)?)?;
    m.add_function(wrap_pyfunction!(solve, m)?)?;
    Ok(())
}
