//! Builds random levels of our own. Positions are counted in blocks of 30 units.

use std::fmt::Write;

use crate::random::Random;

const BLOCK: u32 = 1;
const SLAB: u32 = 40;
const SPIKE: u32 = 8;
const SMALL_SPIKE: u32 = 39;
const SAW: u32 = 88;
const ORB: u32 = 36;
const PAD: u32 = 35;
const BLUE_ORB: u32 = 84;
const BLUE_PAD: u32 = 67;
const PINK_ORB: u32 = 141;
const PINK_PAD: u32 = 140;

#[derive(Clone, Copy, PartialEq)]
pub enum Part {
    Cube,
    Ship,
    Ball,
    Ufo,
    Wave,
}

impl Part {
    pub fn from_letter(letter: char) -> Option<Self> {
        Some(match letter {
            'c' => Self::Cube,
            's' => Self::Ship,
            'b' => Self::Ball,
            'u' => Self::Ufo,
            'w' => Self::Wave,
            _ => return None,
        })
    }

    fn portal(self) -> u32 {
        match self {
            Self::Cube => 12,
            Self::Ship => 13,
            Self::Ball => 47,
            Self::Ufo => 111,
            Self::Wave => 660,
        }
    }

    /// Height of the room in blocks.
    fn room(self) -> f32 {
        if self == Self::Ball { 8.0 } else { 10.0 }
    }
}

struct Builder {
    out: String,
    random: Random,
    /// 0 is easy, 1 is hard.
    hard: f32,
    x: f32,
    /// Set in upside-down sections: the height everything is mirrored at.
    mirror: Option<f32>,
}

/// Writes a level string with `parts` sections, the first one is always a cube.
pub fn level(seed: u64, hard: f32, modes: &[Part], parts: usize) -> String {
    let mut random = Random::new(seed);
    let out = header(&mut random);
    let mut b = Builder {
        out,
        random,
        hard: hard.clamp(0.0, 1.0),
        x: 9.0,
        mirror: None,
    };
    let mut now = Part::Cube;
    for i in 0..parts {
        let next = if i == 0 && b.random.chance(0.6) {
            Part::Cube
        } else {
            b.random.pick(modes)
        };
        if next != now {
            b.enter(next);
            now = next;
        }
        if b.hard > 0.5 && b.random.chance(0.35) {
            let speed = b.random.pick(&[200, 201, 202, 202]);
            b.gate(speed, now);
        }
        if b.hard > 0.6 && now != Part::Wave && b.random.chance(0.15) {
            b.gate(101, now);
            b.section(now);
            b.gate(99, now);
        } else {
            b.section(now);
        }
        // Speed goes back to normal, so that it stays the usual case.
        if b.hard > 0.5 {
            b.gate(201, now);
        }
    }
    b.out
}

fn header(random: &mut Random) -> String {
    let hue = random.part();
    let color = |shift: f32, light: f32| {
        [0.0, 1.0 / 3.0, 2.0 / 3.0].map(|p: f32| {
            let wave = ((hue + shift + p) * std::f32::consts::TAU).cos() * 0.5 + 0.5;
            (255.0 * light * (0.25 + 0.75 * wave)) as u8
        })
    };
    let mut out = String::from("kS38,");
    let channels = [
        (1000, color(0.0, 0.75)),
        (1001, color(0.05, 0.5)),
        (1004, [255; 3]),
        (1, color(0.5, 1.0)),
    ];
    for (channel, [r, g, b]) in channels {
        let _ = write!(out, "1_{r}_2_{g}_3_{b}_6_{channel}_7_1|");
    }
    out + ",kA2,0,kA4,0;"
}

impl Builder {
    /// Places an object with its middle at `x`, `y`.
    fn put(&mut self, id: u32, x: f32, y: f32, hanging: bool) {
        let (y, hanging) = match self.mirror {
            Some(top) => (top - y, !hanging),
            None => (y, hanging),
        };
        let _ = write!(self.out, "1,{id},2,{:.1},3,{:.1}", x * 30.0, y * 30.0);
        if hanging && matches!(id, SPIKE | SMALL_SPIKE | PAD | BLUE_PAD | PINK_PAD) {
            self.out += ",5,1";
        }
        self.out += ";";
    }

    /// Something that stands on the height `y`.
    fn stand(&mut self, id: u32, x: f32, y: f32) {
        let half = match id {
            SMALL_SPIKE => 0.23,
            PAD | BLUE_PAD | PINK_PAD => 0.07,
            _ => 0.5,
        };
        self.put(id, x + 0.5, y + half, false);
    }

    fn hang(&mut self, id: u32, x: f32, y: f32) {
        self.put(
            id,
            x + 0.5,
            y - if id == SMALL_SPIKE { 0.23 } else { 0.5 },
            true,
        );
    }

    fn blocks(&mut self, x: f32, width: i32, low: f32, high: f32) {
        for column in 0..width {
            let mut y = low;
            while y + 0.99 <= high {
                self.put(BLOCK, x + column as f32 + 0.5, y + 0.5, false);
                y += 1.0;
            }
        }
    }

    fn spikes(&mut self, x: f32, count: i32, y: f32) {
        for i in 0..count {
            self.stand(SPIKE, x + i as f32, y);
        }
    }

    /// Free way after an obstacle, shorter in hard levels.
    fn rest(&mut self) {
        let low = 6.5 - 3.5 * self.hard;
        self.x += self.random.float(low, low + 5.0 - 2.0 * self.hard);
        // Not everything lies on the grid.
        if self.random.chance(0.5) {
            self.x = self.x.round();
        }
    }

    /// A portal in a wall, so that there is no way around it.
    fn gate(&mut self, id: u32, mode: Part) {
        self.x += 3.0;
        if mode == Part::Cube {
            self.put(id, self.x, 1.4, false);
            self.x += 3.0;
            return;
        }
        let room = mode.room();
        let low = self.random.int(0, room as i32 - 3) as f32;
        self.blocks(self.x, 1, 0.0, low);
        self.blocks(self.x, 1, low + 3.0, room);
        self.put(id, self.x + 0.5, low + 1.5, false);
        self.x += 4.0;
    }

    fn enter(&mut self, next: Part) {
        // Portals leave the room they were reached in, so aim low.
        self.x += 2.0;
        self.put(next.portal(), self.x, 1.4, false);
        // From high up in a room the way to the portal is closed by a wall.
        for y in 3..12 {
            self.put(BLOCK, self.x, y as f32 + 0.5, false);
        }
        // A ball may arrive upside down.
        self.put(10, self.x + 1.2, 1.4, false);
        self.x += if next == Part::Cube { 5.0 } else { 6.0 };
    }

    fn section(&mut self, part: Part) {
        let end = self.x + self.random.float(28.0, 50.0);
        match part {
            Part::Cube if self.hard > 0.25 && self.random.chance(0.3) => self.upside_down(end),
            Part::Cube => self.cube(end),
            Part::Ball => self.ball(end),
            _ => self.fly(part, end),
        }
    }

    /// The same obstacles, but hanging from a ceiling.
    fn upside_down(&mut self, end: f32) {
        let top = self.random.int(7, 10) as f32;
        let start = self.x;
        let blue = self.hard > 0.45 && self.random.chance(0.4);
        if blue {
            self.stand(BLUE_PAD, self.x, 0.0);
        } else {
            self.put(11, self.x + 0.5, 1.4, false);
        }
        self.mirror = Some(top);
        self.x += 8.0;
        self.cube(end.max(self.x + 18.0));
        if blue {
            self.stand(BLUE_PAD, self.x, 0.0);
        } else {
            self.put(10, self.x + 0.5, 1.4, false);
        }
        let end = self.x + 1.0;
        let mut x = start - 1.0;
        while x < end {
            self.put(BLOCK, x + 0.5, -0.5, false);
            x += 1.0;
        }
        self.mirror = None;
        self.x += 8.0;
    }

    fn cube(&mut self, end: f32) {
        while self.x < end {
            let kinds = 4 + (self.hard * 9.0) as i32;
            match self.random.int(0, kinds) {
                0 | 1 => {
                    let most = if self.hard > 0.55 {
                        3
                    } else {
                        1 + i32::from(self.hard > 0.12)
                    };
                    let count = self.random.int(1, most);
                    self.spikes(self.x, count, 0.0);
                    self.x += count as f32;
                }
                2 => {
                    // Low spikes, sometimes next to a real one.
                    let count = self.random.int(1, 2);
                    for i in 0..count {
                        self.stand(SMALL_SPIKE, self.x + i as f32, 0.0);
                    }
                    if self.random.chance(self.hard) {
                        self.stand(SPIKE, self.x + count as f32, 0.0);
                    }
                    self.x += count as f32 + 1.0;
                }
                3 => self.platform(),
                4 | 5 => self.stairs(),
                6 | 7 => self.orbs(),
                8 => self.pad(),
                9 => self.pillars(),
                10 => self.tunnel(),
                11 => {
                    // Half sunk into the ground.
                    self.put(SAW, self.x + 1.0, -0.6, false);
                    self.x += 2.0;
                }
                _ => self.blue_jump(),
            }
            self.rest();
        }
    }

    /// A long block to walk on, with spikes on top.
    fn platform(&mut self) {
        let width = self.random.int(3, 9);
        self.blocks(self.x, width, 0.0, 1.0);
        if width > 6 && self.random.chance(0.3 + self.hard * 0.6) {
            let count = 1 + i32::from(self.random.chance(self.hard));
            self.spikes(self.x + 4.0, count, 1.0);
        }
        self.x += width as f32;
        if self.random.chance(self.hard) {
            self.spikes(self.x, 1, 0.0);
            self.x += 1.0;
        }
    }

    /// Blocks that get higher or lower, with spikes in between.
    fn stairs(&mut self) {
        let steps = self.random.int(2, 5);
        let mut height = 1;
        for i in 0..steps {
            let width = self.random.int(1, 3);
            let slab = self.random.chance(0.25);
            if slab {
                for c in 0..width {
                    self.put(SLAB, self.x + c as f32 + 0.5, height as f32 - 0.27, false);
                }
            } else {
                self.blocks(self.x, width, 0.0, height as f32);
            }
            self.x += width as f32;
            if i + 1 < steps {
                let gap = self.random.int(2, 3);
                self.spikes(self.x, gap, 0.0);
                self.x += gap as f32;
                height = (height + self.random.pick(&[1, 1, 0, -1, -2])).clamp(1, 5);
            }
        }
    }

    /// Too wide to jump over without the orbs.
    fn orbs(&mut self) {
        let count = self.random.int(1, 1 + (self.hard * 3.0) as i32);
        let mut x = self.x + 2.6;
        let mut y = 2.3;
        for _ in 0..count {
            let pink = self.hard > 0.5 && self.random.chance(0.25);
            self.put(if pink { PINK_ORB } else { ORB }, x, y, false);
            x += if pink {
                3.4
            } else {
                self.random.float(3.9, 4.6)
            };
            y = (y + self.random.float(-0.6, 0.6)).clamp(1.7, 3.4);
        }
        let width = (x - self.x - 1.5) as i32;
        self.spikes(self.x, width.max(3), 0.0);
        self.x += width.max(3) as f32;
    }

    fn pad(&mut self) {
        let pink = self.random.chance(0.3);
        self.stand(if pink { PINK_PAD } else { PAD }, self.x, 0.0);
        let gap = if pink { 3 } else { 4 };
        self.spikes(self.x + 1.5, gap, 0.0);
        self.x += gap as f32 + 1.5;
        if self.random.chance(0.6) {
            let height = if pink { 2.0 } else { 3.0 };
            let width = self.random.int(3, 6);
            self.blocks(self.x, width, 0.0, height);
            self.x += width as f32;
        }
    }

    /// Single columns over a pit.
    fn pillars(&mut self) {
        let mut height = 1;
        let count = self.random.int(3, 6);
        for i in 0..count {
            self.blocks(self.x, 1, height as f32 - 1.0, height as f32);
            if i + 1 < count {
                self.spikes(self.x + 1.0, 3, 0.0);
            }
            self.x += 4.0;
            height = (height + self.random.int(-1, 1)).clamp(1, 4);
        }
        self.x -= 3.0;
    }

    /// A low ceiling where one jump too many is deadly.
    fn tunnel(&mut self) {
        let width = self.random.int(6, 12);
        let height = self.random.int(3, 4) as f32;
        self.blocks(self.x, width, height, height + 1.0);
        for i in 1..width - 1 {
            self.hang(SMALL_SPIKE, self.x + i as f32, height);
        }
        if height > 3.0 {
            self.spikes(self.x + (width / 2) as f32, 1, 0.0);
        }
        self.x += width as f32;
    }

    /// Up to a ceiling with a blue orb and back down with another one.
    fn blue_jump(&mut self) {
        let top = self.random.int(6, 8) as f32;
        let width = self.random.int(9, 13);
        self.put(BLUE_ORB, self.x + 1.5, 2.2, false);
        self.blocks(self.x, width, top, top + 1.0);
        self.spikes(self.x + 2.0, width - 3, 0.0);
        self.put(BLUE_ORB, self.x + width as f32 - 1.5, top - 2.2, false);
        self.x += width as f32 + 5.0;
    }

    fn ball(&mut self, end: f32) {
        let room = Part::Ball.room();
        while self.x < end {
            let up = self.random.chance(0.5);
            let count = self.random.int(1, 1 + (self.hard * 4.0) as i32);
            let height = if self.random.chance(self.hard * 0.7) {
                self.random.int(1, 2)
            } else {
                0
            };
            self.mirror = up.then_some(room);
            if height > 0 {
                self.blocks(self.x, count + 2, 0.0, height as f32);
                self.spikes(self.x, 1, height as f32);
                self.x += 1.0;
            }
            self.spikes(self.x, count, height as f32);
            self.x += count as f32;
            self.mirror = None;
            self.rest();
        }
    }

    /// Ship, UFO and wave: walls with a gap to fly through.
    fn fly(&mut self, part: Part, end: f32) {
        let room = part.room();
        let (easy, tight) = match part {
            Part::Wave => (6.0, 2.4),
            Part::Ufo => (6.5, 3.2),
            _ => (6.0, 2.6),
        };
        let mut middle = 4.0;
        while self.x < end {
            let gap = easy + (tight - easy) * self.hard * self.random.float(0.6, 1.0);
            let far = 1.5 + 3.0 * self.hard;
            let next: f32 = middle + self.random.float(-far, far);
            middle = next.clamp(gap / 2.0, room - gap / 2.0);
            let low = (middle - gap / 2.0).round();
            let high = (low + gap.ceil()).min(room);
            let kind = self.random.part();
            if kind < 0.2 {
                // Something in the middle of the way.
                let y = self.random.int(2, 6) as f32;
                let size = self.random.int(1, 2);
                self.blocks(self.x, size, y, y + size as f32);
                self.x += size as f32;
            } else if kind < 0.3 {
                let y = self.random_height();
                self.put(SAW, self.x + 1.0, y, false);
                self.x += 2.0;
            } else {
                let width = self.random.int(1, 2 + (self.hard * 7.0) as i32);
                let spikes = self.random.chance(0.5);
                self.blocks(self.x, width, 0.0, low);
                self.blocks(self.x, width, high, room);
                if spikes {
                    let at = self.x + (width / 2) as f32;
                    self.stand(SPIKE, at, low);
                    if gap > 3.5 {
                        self.hang(SPIKE, at, high);
                    }
                }
                self.x += width as f32;
            }
            self.rest();
        }
    }

    fn random_height(&mut self) -> f32 {
        if self.random.chance(0.5) { 0.0 } else { 9.5 }
    }
}
