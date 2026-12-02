//! Native Rust Arcade Suite for Cat S22 Flip
//!
//! Gameplay & designs ported from `lframosferreira/bevy-games`
//! (https://github.com/lframosferreira/bevy-games), Copyright (c) 2023 lframosferreira,
//! licensed under the MIT License (InkSpill originally inspired by Al Sweigart).
//!
//! Rendered natively on our zero-GPU-hang tiny-skia Wayland engine so all 6
//! games run at smooth 60 FPS on Qualcomm Adreno 308 / QM215 with full physical
//! keypad (D-pad + Enter + 1..9) and touch controls, synced to all 5 shell themes.

use std::collections::VecDeque;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::gfx::{Canvas, FontCache, Rgba};
use crate::sway::sway_cmd;
use crate::sys::{claim_single_instance, haptic_if, take_app_ipc};
use crate::theme::{Prefs, Theme};
use crate::wayland::{InputEvent, KeyAction, WaylandWindow, WindowMode};

// =========================================================================
// Lightweight xorshift64 PRNG (zero extra crate dependencies)
// =========================================================================

struct Rng(u64);

impl Rng {
    fn new() -> Self {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9e37_79b9_7f4a_7c15);
        Self(seed ^ 0xa076_1d64_78bd_642f | 1)
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn range(&mut self, max: usize) -> usize {
        if max == 0 {
            0
        } else {
            (self.next_u64() as usize) % max
        }
    }
}

// =========================================================================
// High Score Persistence (~/.config/cat-s22flip/scores.conf)
// =========================================================================

#[derive(Default, Clone)]
struct HighScores {
    snake: u32,
    g2048: u32,
    flappy: u32,
    dino: u32,
    invaders: u32,
    inkspill_wins: u32,
}

impl HighScores {
    fn path() -> PathBuf {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/home/cat".into());
        PathBuf::from(home).join(".config/cat-s22flip/scores.conf")
    }

    fn load() -> Self {
        let mut s = Self::default();
        if let Ok(raw) = fs::read_to_string(Self::path()) {
            for line in raw.lines() {
                if let Some((k, v)) = line.split_once('=') {
                    let n = v.trim().parse::<u32>().unwrap_or(0);
                    match k.trim() {
                        "snake" => s.snake = n,
                        "g2048" => s.g2048 = n,
                        "flappy" => s.flappy = n,
                        "dino" => s.dino = n,
                        "invaders" => s.invaders = n,
                        "inkspill_wins" => s.inkspill_wins = n,
                        _ => {}
                    }
                }
            }
        }
        s
    }

    fn save(&self) {
        let p = Self::path();
        if let Some(parent) = p.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let body = format!(
            "snake={}\ng2048={}\nflappy={}\ndino={}\ninvaders={}\ninkspill_wins={}\n",
            self.snake, self.g2048, self.flappy, self.dino, self.invaders, self.inkspill_wins
        );
        let _ = fs::write(p, body);
    }
}

// =========================================================================
// Game 1: Snake
// =========================================================================

const SNAKE_W: i32 = 16;
const SNAKE_H: i32 = 18;

struct SnakeGame {
    body: VecDeque<(i32, i32)>,
    dir: (i32, i32),
    next_dir: (i32, i32),
    food: (i32, i32),
    score: u32,
    over: bool,
    last_step: Instant,
}

impl SnakeGame {
    fn new(rng: &mut Rng) -> Self {
        let mut body = VecDeque::new();
        body.push_back((8, 9));
        body.push_back((7, 9));
        body.push_back((6, 9));
        let mut g = Self {
            body,
            dir: (1, 0),
            next_dir: (1, 0),
            food: (12, 9),
            score: 0,
            over: false,
            last_step: Instant::now(),
        };
        g.spawn_food(rng);
        g
    }

    fn spawn_food(&mut self, rng: &mut Rng) {
        for _ in 0..200 {
            let p = (rng.range(SNAKE_W as usize) as i32, rng.range(SNAKE_H as usize) as i32);
            if !self.body.contains(&p) {
                self.food = p;
                return;
            }
        }
    }

    fn set_dir(&mut self, d: (i32, i32)) {
        if d.0 + self.dir.0 != 0 || d.1 + self.dir.1 != 0 {
            self.next_dir = d;
        }
    }

    fn tick(&mut self, rng: &mut Rng, scores: &mut HighScores, haptics: bool) -> bool {
        if self.over {
            return false;
        }
        let step_ms = (175u64).saturating_sub((self.score as u64) * 3).max(78);
        if self.last_step.elapsed() < Duration::from_millis(step_ms) {
            return false;
        }
        self.last_step = Instant::now();
        self.dir = self.next_dir;
        let head = *self.body.front().unwrap();
        let nh = (head.0 + self.dir.0, head.1 + self.dir.1);
        if nh.0 < 0 || nh.0 >= SNAKE_W || nh.1 < 0 || nh.1 >= SNAKE_H || self.body.contains(&nh) {
            self.over = true;
            haptic_if(haptics, 55);
            return true;
        }
        self.body.push_front(nh);
        if nh == self.food {
            self.score += 1;
            if self.score > scores.snake {
                scores.snake = self.score;
                scores.save();
            }
            haptic_if(haptics, 18);
            self.spawn_food(rng);
        } else {
            self.body.pop_back();
        }
        true
    }
}

// =========================================================================
// Game 2: 2048 (twenty-48)
// =========================================================================

struct Game2048 {
    grid: [[u32; 4]; 4],
    score: u32,
    over: bool,
    won: bool,
}

impl Game2048 {
    fn new(rng: &mut Rng) -> Self {
        let mut g = Self {
            grid: [[0; 4]; 4],
            score: 0,
            over: false,
            won: false,
        };
        g.spawn(rng);
        g.spawn(rng);
        g
    }

    fn spawn(&mut self, rng: &mut Rng) {
        let mut empty = Vec::new();
        for r in 0..4 {
            for c in 0..4 {
                if self.grid[r][c] == 0 {
                    empty.push((r, c));
                }
            }
        }
        if !empty.is_empty() {
            let (r, c) = empty[rng.range(empty.len())];
            self.grid[r][c] = if rng.range(10) == 0 { 4 } else { 2 };
        }
    }

    fn slide_line(line: [u32; 4]) -> ([u32; 4], u32) {
        let mut vals: Vec<u32> = line.into_iter().filter(|&v| v > 0).collect();
        let mut out = [0u32; 4];
        let mut gained = 0u32;
        let mut wi = 0usize;
        let mut ri = 0usize;
        while ri < vals.len() {
            if ri + 1 < vals.len() && vals[ri] == vals[ri + 1] {
                let m = vals[ri] * 2;
                out[wi] = m;
                gained += m;
                ri += 2;
            } else {
                out[wi] = vals[ri];
                ri += 1;
            }
            wi += 1;
        }
        vals.clear();
        (out, gained)
    }

    fn has_moves(&self) -> bool {
        for r in 0..4 {
            for c in 0..4 {
                if self.grid[r][c] == 0 {
                    return true;
                }
                if c + 1 < 4 && self.grid[r][c] == self.grid[r][c + 1] {
                    return true;
                }
                if r + 1 < 4 && self.grid[r][c] == self.grid[r + 1][c] {
                    return true;
                }
            }
        }
        false
    }

    fn move_dir(&mut self, dir: u8, rng: &mut Rng, scores: &mut HighScores, haptics: bool) {
        if self.over {
            return;
        }
        let prev = self.grid;
        let mut gained = 0u32;
        match dir {
            0 => {
                // Left
                for r in 0..4 {
                    let (nl, g) = Self::slide_line(self.grid[r]);
                    self.grid[r] = nl;
                    gained += g;
                }
            }
            1 => {
                // Right
                for r in 0..4 {
                    let mut row = self.grid[r];
                    row.reverse();
                    let (mut nl, g) = Self::slide_line(row);
                    nl.reverse();
                    self.grid[r] = nl;
                    gained += g;
                }
            }
            2 => {
                // Up
                for c in 0..4 {
                    let col = [self.grid[0][c], self.grid[1][c], self.grid[2][c], self.grid[3][c]];
                    let (nl, g) = Self::slide_line(col);
                    for r in 0..4 {
                        self.grid[r][c] = nl[r];
                    }
                    gained += g;
                }
            }
            _ => {
                // Down
                for c in 0..4 {
                    let col = [self.grid[3][c], self.grid[2][c], self.grid[1][c], self.grid[0][c]];
                    let (nl, g) = Self::slide_line(col);
                    for r in 0..4 {
                        self.grid[3 - r][c] = nl[r];
                    }
                    gained += g;
                }
            }
        }

        if self.grid != prev {
            self.score += gained;
            if self.score > scores.g2048 {
                scores.g2048 = self.score;
                scores.save();
            }
            for r in 0..4 {
                for c in 0..4 {
                    if self.grid[r][c] >= 2048 {
                        self.won = true;
                    }
                }
            }
            self.spawn(rng);
            haptic_if(haptics, if gained > 0 { 20 } else { 10 });
            if !self.has_moves() {
                self.over = true;
                haptic_if(haptics, 50);
            }
        }
    }
}

// =========================================================================
// Game 3: Flappy Bird
// =========================================================================

struct Pipe {
    x: f32,
    gap_y: f32,
    scored: bool,
}

struct FlappyGame {
    bird_y: f32,
    bird_vy: f32,
    pipes: Vec<Pipe>,
    score: u32,
    started: bool,
    over: bool,
    last_frame: Instant,
}

impl FlappyGame {
    fn new() -> Self {
        Self {
            bird_y: 250.0,
            bird_vy: 0.0,
            pipes: Vec::new(),
            score: 0,
            started: false,
            over: false,
            last_frame: Instant::now(),
        }
    }

    fn flap(&mut self, haptics: bool) {
        if self.over {
            return;
        }
        self.started = true;
        self.bird_vy = -345.0;
        haptic_if(haptics, 12);
    }

    fn tick(&mut self, rng: &mut Rng, scores: &mut HighScores, haptics: bool) -> bool {
        let dt = self.last_frame.elapsed().as_secs_f32().clamp(0.001, 0.05);
        self.last_frame = Instant::now();
        if !self.started || self.over {
            return false;
        }

        self.bird_vy += 960.0 * dt;
        self.bird_y += self.bird_vy * dt;

        let bird_x = 128.0f32;
        let bird_r = 15.0f32;
        let play_top = 60.0f32;
        let ground_y = 510.0f32;
        let gap_h = 138.0f32;
        let pipe_w = 56.0f32;

        if self.pipes.is_empty() || self.pipes.last().unwrap().x < 285.0 {
            let gy = 155.0 + (rng.range(200) as f32);
            self.pipes.push(Pipe {
                x: 500.0,
                gap_y: gy,
                scored: false,
            });
        }

        let speed = 165.0 + (self.score as f32 * 3.0).min(85.0);
        for p in &mut self.pipes {
            p.x -= speed * dt;
            if !p.scored && p.x + pipe_w < bird_x {
                p.scored = true;
                self.score += 1;
                if self.score > scores.flappy {
                    scores.flappy = self.score;
                    scores.save();
                }
                haptic_if(haptics, 16);
            }
            // Collision check
            if bird_x + bird_r > p.x && bird_x - bird_r < p.x + pipe_w {
                if bird_y_hits(self.bird_y, bird_r, p.gap_y, gap_h) {
                    self.over = true;
                    haptic_if(haptics, 55);
                }
            }
        }
        self.pipes.retain(|p| p.x + pipe_w > -20.0);

        if self.bird_y - bird_r < play_top || self.bird_y + bird_r > ground_y {
            self.bird_y = self.bird_y.clamp(play_top + bird_r, ground_y - bird_r);
            self.over = true;
            haptic_if(haptics, 55);
        }
        true
    }
}

fn bird_y_hits(by: f32, br: f32, gap_y: f32, gap_h: f32) -> bool {
    by - br < gap_y - gap_h * 0.5 || by + br > gap_y + gap_h * 0.5
}

// =========================================================================
// Game 4: Chrome Dino Runner
// =========================================================================

struct Cactus {
    x: f32,
    w: f32,
    h: f32,
}

struct DinoGame {
    dino_y: f32, // height above ground (0 = standing)
    dino_vy: f32,
    cacti: Vec<Cactus>,
    dist: f32,
    score: u32,
    over: bool,
    spawn_cd: f32,
    last_frame: Instant,
}

impl DinoGame {
    fn new() -> Self {
        Self {
            dino_y: 0.0,
            dino_vy: 0.0,
            cacti: Vec::new(),
            dist: 0.0,
            score: 0,
            over: false,
            spawn_cd: 0.9,
            last_frame: Instant::now(),
        }
    }

    fn jump(&mut self, haptics: bool) {
        if !self.over && self.dino_y <= 1.0 {
            self.dino_vy = 540.0;
            haptic_if(haptics, 14);
        }
    }

    fn fast_drop(&mut self) {
        if !self.over && self.dino_y > 1.0 && self.dino_vy > -380.0 {
            self.dino_vy = -520.0;
        }
    }

    fn tick(&mut self, rng: &mut Rng, scores: &mut HighScores, haptics: bool) -> bool {
        let dt = self.last_frame.elapsed().as_secs_f32().clamp(0.001, 0.05);
        self.last_frame = Instant::now();
        if self.over {
            return false;
        }

        // Physics
        self.dino_vy -= 1420.0 * dt;
        self.dino_y += self.dino_vy * dt;
        if self.dino_y <= 0.0 {
            self.dino_y = 0.0;
            self.dino_vy = 0.0;
        }

        let speed = 240.0 + (self.dist * 0.015).min(220.0);
        self.dist += speed * dt;
        let ns = (self.dist / 22.0) as u32;
        if ns > self.score {
            self.score = ns;
            if self.score > scores.dino {
                scores.dino = self.score;
                scores.save();
            }
        }

        self.spawn_cd -= dt;
        if self.spawn_cd <= 0.0 {
            let cw = 18.0 + (rng.range(3) as f32) * 10.0;
            let ch = 34.0 + (rng.range(3) as f32) * 14.0;
            self.cacti.push(Cactus { x: 510.0, w: cw, h: ch });
            self.spawn_cd = (0.85 + (rng.range(80) as f32) / 100.0) * (240.0 / speed).max(0.65);
        }

        // Dino hitbox: x in [72..106], y above ground [dino_y..dino_y+42]
        let dx1 = 76.0f32;
        let dx2 = 104.0f32;
        for c in &mut self.cacti {
            c.x -= speed * dt;
            if dx2 > c.x + 3.0 && dx1 < c.x + c.w - 3.0 && self.dino_y < c.h - 4.0 {
                self.over = true;
                haptic_if(haptics, 55);
            }
        }
        self.cacti.retain(|c| c.x + c.w > -20.0);
        true
    }
}

// =========================================================================
// Game 5: Space Invaders
// =========================================================================

struct Alien {
    x: f32,
    y: f32,
    row: u8,
    alive: bool,
}

struct SpaceInvaders {
    player_x: f32,
    aliens: Vec<Alien>,
    alien_dir: f32,
    shots: Vec<(f32, f32)>,
    bombs: Vec<(f32, f32)>,
    score: u32,
    wave: u32,
    lives: u8,
    over: bool,
    bomb_cd: f32,
    fire_cd: f32,
    last_frame: Instant,
}

impl SpaceInvaders {
    fn new() -> Self {
        let mut g = Self {
            player_x: 240.0,
            aliens: Vec::new(),
            alien_dir: 1.0,
            shots: Vec::new(),
            bombs: Vec::new(),
            score: 0,
            wave: 1,
            lives: 3,
            over: false,
            bomb_cd: 1.1,
            fire_cd: 0.0,
            last_frame: Instant::now(),
        };
        g.spawn_wave();
        g
    }

    fn spawn_wave(&mut self) {
        self.aliens.clear();
        for r in 0..4u8 {
            for c in 0..6u8 {
                self.aliens.push(Alien {
                    x: 56.0 + (c as f32) * 62.0,
                    y: 94.0 + (r as f32) * 42.0,
                    row: r,
                    alive: true,
                });
            }
        }
        self.alien_dir = 1.0;
        self.shots.clear();
        self.bombs.clear();
    }

    fn move_player(&mut self, dx: f32) {
        if !self.over {
            self.player_x = (self.player_x + dx).clamp(36.0, 444.0);
        }
    }

    fn fire(&mut self, haptics: bool) {
        if !self.over && self.fire_cd <= 0.0 && self.shots.len() < 3 {
            self.shots.push((self.player_x, 476.0));
            self.fire_cd = 0.22;
            haptic_if(haptics, 10);
        }
    }

    fn tick(&mut self, rng: &mut Rng, scores: &mut HighScores, haptics: bool) -> bool {
        let dt = self.last_frame.elapsed().as_secs_f32().clamp(0.001, 0.05);
        self.last_frame = Instant::now();
        if self.over {
            return false;
        }
        if self.fire_cd > 0.0 {
            self.fire_cd = (self.fire_cd - dt).max(0.0);
        }

        // Move player shots
        for s in &mut self.shots {
            s.1 -= 420.0 * dt;
        }
        self.shots.retain(|s| s.1 > 56.0);

        // Move aliens
        let alive_count = self.aliens.iter().filter(|a| a.alive).count();
        if alive_count == 0 {
            self.wave += 1;
            self.score += 100;
            if self.score > scores.invaders {
                scores.invaders = self.score;
                scores.save();
            }
            self.spawn_wave();
            return true;
        }

        let speed = (38.0 + (self.wave as f32) * 14.0 + ((24 - alive_count) as f32) * 3.8).min(170.0);
        let mut hit_edge = false;
        for a in &mut self.aliens {
            if !a.alive {
                continue;
            }
            a.x += self.alien_dir * speed * dt;
            if a.x < 30.0 || a.x > 450.0 {
                hit_edge = true;
            }
        }
        if hit_edge {
            self.alien_dir = -self.alien_dir;
            for a in &mut self.aliens {
                if a.alive {
                    a.y += 18.0;
                    if a.y >= 460.0 {
                        self.over = true;
                        haptic_if(haptics, 60);
                    }
                }
            }
        }

        // Shot vs alien collisions
        let mut remaining_shots = Vec::with_capacity(self.shots.len());
        for (sx, sy) in self.shots.drain(..) {
            let mut hit = false;
            for a in &mut self.aliens {
                if a.alive && (sx - a.x).abs() < 20.0 && (sy - a.y).abs() < 16.0 {
                    a.alive = false;
                    hit = true;
                    let pts = (4 - a.row as u32) * 10;
                    self.score += pts;
                    if self.score > scores.invaders {
                        scores.invaders = self.score;
                        scores.save();
                    }
                    haptic_if(haptics, 14);
                    break;
                }
            }
            if !hit {
                remaining_shots.push((sx, sy));
            }
        }
        self.shots = remaining_shots;

        // Alien bombs
        self.bomb_cd -= dt;
        if self.bomb_cd <= 0.0 {
            let living: Vec<(f32, f32)> = self.aliens.iter().filter(|a| a.alive).map(|a| (a.x, a.y)).collect();
            if !living.is_empty() {
                let (bx, by) = living[rng.range(living.len())];
                self.bombs.push((bx, by + 12.0));
            }
            self.bomb_cd = (1.15 - (self.wave as f32) * 0.1).max(0.45);
        }

        let mut remaining_bombs = Vec::with_capacity(self.bombs.len());
        for (bx, by) in self.bombs.drain(..) {
            let ny = by + (210.0 + (self.wave as f32) * 20.0) * dt;
            if (bx - self.player_x).abs() < 24.0 && (ny - 492.0).abs() < 16.0 {
                haptic_if(haptics, 45);
                if self.lives > 1 {
                    self.lives -= 1;
                } else {
                    self.lives = 0;
                    self.over = true;
                }
            } else if ny < 524.0 {
                remaining_bombs.push((bx, ny));
            }
        }
        self.bombs = remaining_bombs;
        true
    }
}

// =========================================================================
// Game 6: InkSpill (Flood-Fill Puzzle)
// =========================================================================

const INK_N: usize = 10;
const INK_MAX_MOVES: u32 = 20;
const INK_PALETTE: [Rgba; 6] = [
    Rgba(235, 77, 75, 255),   // 1: Crimson
    Rgba(255, 179, 0, 255),   // 2: Amber
    Rgba(46, 204, 113, 255),  // 3: Emerald
    Rgba(52, 152, 219, 255),  // 4: Azure
    Rgba(155, 89, 182, 255),  // 5: Amethyst
    Rgba(236, 240, 241, 255), // 6: Ivory
];

struct InkSpillGame {
    board: [[u8; INK_N]; INK_N],
    moves: u32,
    cursor: usize,
    won: bool,
    over: bool,
}

impl InkSpillGame {
    fn new(rng: &mut Rng) -> Self {
        let mut board = [[0u8; INK_N]; INK_N];
        for r in 0..INK_N {
            for c in 0..INK_N {
                board[r][c] = rng.range(6) as u8;
            }
        }
        let cursor = ((board[0][0] + 1) % 6) as usize;
        Self {
            board,
            moves: 0,
            cursor,
            won: false,
            over: false,
        }
    }

    fn flood(&mut self, new_col: u8, scores: &mut HighScores, haptics: bool) {
        if self.over || self.won {
            return;
        }
        let old_col = self.board[0][0];
        if new_col == old_col || new_col >= 6 {
            return;
        }
        let mut q = VecDeque::new();
        let mut vis = [[false; INK_N]; INK_N];
        q.push_back((0usize, 0usize));
        vis[0][0] = true;
        while let Some((r, c)) = q.pop_front() {
            self.board[r][c] = new_col;
            let dirs = [(1isize, 0), (-1, 0), (0, 1), (0, -1)];
            for (dr, dc) in dirs {
                let nr = r as isize + dr;
                let nc = c as isize + dc;
                if nr >= 0 && nr < INK_N as isize && nc >= 0 && nc < INK_N as isize {
                    let (ur, uc) = (nr as usize, nc as usize);
                    if !vis[ur][uc] && self.board[ur][uc] == old_col {
                        vis[ur][uc] = true;
                        q.push_back((ur, uc));
                    }
                }
            }
        }
        self.moves += 1;
        haptic_if(haptics, 16);

        let all_same = self.board.iter().all(|row| row.iter().all(|&v| v == new_col));
        if all_same {
            self.won = true;
            scores.inkspill_wins += 1;
            scores.save();
            haptic_if(haptics, 45);
        } else if self.moves >= INK_MAX_MOVES {
            self.over = true;
            haptic_if(haptics, 55);
        }
    }
}

// =========================================================================
// Main Arcade Runner
// =========================================================================

enum ActiveGame {
    Menu,
    Snake(SnakeGame),
    G2048(Game2048),
    Flappy(FlappyGame),
    Dino(DinoGame),
    Invaders(SpaceInvaders),
    InkSpill(InkSpillGame),
}

const GAME_CARDS: [(&str, &str, &str); 6] = [
    ("Snake", "Classic grid arcade", "D-pad / Tap"),
    ("2048", "Slide & merge tiles", "D-pad / Tap"),
    ("Flappy", "Tap to fly pipes", "Enter / Tap"),
    ("Dino Run", "Jump over cacti", "Up / Enter"),
    ("Invaders", "Defend from aliens", "L/R + Enter"),
    ("InkSpill", "Flood-fill in 20", "1-6 / D-pad"),
];

pub fn run_games() {
    claim_single_instance("/tmp/cat-s22flip-games.pid");
    let mut win = WaylandWindow::connect(WindowMode::App {
        title: "Arcade Games".into(),
        app_id: "cat-s22flip-games".into(),
    });
    let mut fonts = FontCache::load();
    let mut canvas = Canvas::new(win.state.width, win.state.height);
    let mut prefs = Prefs::load();
    let mut scores = HighScores::load();
    let mut rng = Rng::new();

    let mut game = ActiveGame::Menu;
    let mut menu_sel: usize = 0;
    let mut dirty = true;
    let mut last_pref_check = Instant::now();

    let launch_game = |idx: usize, rng: &mut Rng| -> ActiveGame {
        match idx {
            0 => ActiveGame::Snake(SnakeGame::new(rng)),
            1 => ActiveGame::G2048(Game2048::new(rng)),
            2 => ActiveGame::Flappy(FlappyGame::new()),
            3 => ActiveGame::Dino(DinoGame::new()),
            4 => ActiveGame::Invaders(SpaceInvaders::new()),
            _ => ActiveGame::InkSpill(InkSpillGame::new(rng)),
        }
    };

    loop {
        let poll_ms = match game {
            ActiveGame::Flappy(_) | ActiveGame::Dino(_) | ActiveGame::Invaders(_) => 16,
            ActiveGame::Snake(_) => 35,
            _ => 120,
        };
        let events = win.poll_events(poll_ms);
        if win.state.closed {
            break;
        }

        let w = win.state.width as f32;
        let h = win.state.height as f32;

        // Hardware Back IPC from Sway
        if let Some(cmd) = take_app_ipc("games") {
            if cmd == "back" {
                match game {
                    ActiveGame::Menu => {
                        sway_cmd("workspace number 1");
                    }
                    _ => {
                        game = ActiveGame::Menu;
                        dirty = true;
                    }
                }
            }
        }

        for ev in events {
            match ev {
                InputEvent::Close => win.state.closed = true,
                InputEvent::Key(act) => match &mut game {
                    ActiveGame::Menu => {
                        haptic_if(prefs.haptics, 12);
                        match act {
                            KeyAction::Up => menu_sel = (menu_sel + 4) % 6,
                            KeyAction::Down => menu_sel = (menu_sel + 2) % 6,
                            KeyAction::Left | KeyAction::Right => menu_sel ^= 1,
                            KeyAction::Enter => game = launch_game(menu_sel, &mut rng),
                            KeyAction::Char(c) if ('1'..='6').contains(&c) => {
                                let idx = (c as usize) - ('1' as usize);
                                menu_sel = idx;
                                game = launch_game(idx, &mut rng);
                            }
                            KeyAction::Back | KeyAction::Home => {
                                sway_cmd("workspace number 1");
                            },
                            _ => {}
                        }
                        dirty = true;
                    }
                    ActiveGame::Snake(s) => {
                        match act {
                            KeyAction::Up | KeyAction::Char('2') => s.set_dir((0, -1)),
                            KeyAction::Down | KeyAction::Char('8') => s.set_dir((0, 1)),
                            KeyAction::Left | KeyAction::Char('4') => s.set_dir((-1, 0)),
                            KeyAction::Right | KeyAction::Char('6') => s.set_dir((1, 0)),
                            KeyAction::Enter | KeyAction::Char('5') if s.over => {
                                *s = SnakeGame::new(&mut rng);
                            }
                            KeyAction::Back => game = ActiveGame::Menu,
                            KeyAction::Home => {
                                sway_cmd("workspace number 1");
                            },
                            _ => {}
                        }
                        dirty = true;
                    }
                    ActiveGame::G2048(g) => {
                        match act {
                            KeyAction::Left | KeyAction::Char('4') => {
                                g.move_dir(0, &mut rng, &mut scores, prefs.haptics)
                            }
                            KeyAction::Right | KeyAction::Char('6') => {
                                g.move_dir(1, &mut rng, &mut scores, prefs.haptics)
                            }
                            KeyAction::Up | KeyAction::Char('2') => {
                                g.move_dir(2, &mut rng, &mut scores, prefs.haptics)
                            }
                            KeyAction::Down | KeyAction::Char('8') => {
                                g.move_dir(3, &mut rng, &mut scores, prefs.haptics)
                            }
                            KeyAction::Enter if g.over => *g = Game2048::new(&mut rng),
                            KeyAction::Back => game = ActiveGame::Menu,
                            KeyAction::Home => {
                                sway_cmd("workspace number 1");
                            },
                            _ => {}
                        }
                        dirty = true;
                    }
                    ActiveGame::Flappy(f) => {
                        match act {
                            KeyAction::Enter | KeyAction::Up | KeyAction::Char('5') | KeyAction::Char('2') | KeyAction::Char(' ') => {
                                if f.over {
                                    *f = FlappyGame::new();
                                } else {
                                    f.flap(prefs.haptics);
                                }
                            }
                            KeyAction::Back => game = ActiveGame::Menu,
                            KeyAction::Home => {
                                sway_cmd("workspace number 1");
                            },
                            _ => {}
                        }
                        dirty = true;
                    }
                    ActiveGame::Dino(d) => {
                        match act {
                            KeyAction::Enter | KeyAction::Up | KeyAction::Char('5') | KeyAction::Char('2') | KeyAction::Char(' ') => {
                                if d.over {
                                    *d = DinoGame::new();
                                } else {
                                    d.jump(prefs.haptics);
                                }
                            }
                            KeyAction::Down | KeyAction::Char('8') => d.fast_drop(),
                            KeyAction::Back => game = ActiveGame::Menu,
                            KeyAction::Home => {
                                sway_cmd("workspace number 1");
                            },
                            _ => {}
                        }
                        dirty = true;
                    }
                    ActiveGame::Invaders(inv) => {
                        match act {
                            KeyAction::Left | KeyAction::Char('4') => inv.move_player(-26.0),
                            KeyAction::Right | KeyAction::Char('6') => inv.move_player(26.0),
                            KeyAction::Enter | KeyAction::Up | KeyAction::Char('5') | KeyAction::Char('2') | KeyAction::Char(' ') => {
                                if inv.over {
                                    *inv = SpaceInvaders::new();
                                } else {
                                    inv.fire(prefs.haptics);
                                }
                            }
                            KeyAction::Back => game = ActiveGame::Menu,
                            KeyAction::Home => {
                                sway_cmd("workspace number 1");
                            },
                            _ => {}
                        }
                        dirty = true;
                    }
                    ActiveGame::InkSpill(ink) => {
                        match act {
                            KeyAction::Left => ink.cursor = (ink.cursor + 5) % 6,
                            KeyAction::Right => ink.cursor = (ink.cursor + 1) % 6,
                            KeyAction::Enter => {
                                if ink.over || ink.won {
                                    *ink = InkSpillGame::new(&mut rng);
                                } else {
                                    let c = ink.cursor as u8;
                                    ink.flood(c, &mut scores, prefs.haptics);
                                }
                            }
                            KeyAction::Char(ch) if ('1'..='6').contains(&ch) => {
                                let c = (ch as u8) - b'1';
                                ink.cursor = c as usize;
                                ink.flood(c, &mut scores, prefs.haptics);
                            }
                            KeyAction::Back => game = ActiveGame::Menu,
                            KeyAction::Home => {
                                sway_cmd("workspace number 1");
                            },
                            _ => {}
                        }
                        dirty = true;
                    }
                },
                InputEvent::TouchUp(x, y) => {
                    haptic_if(prefs.haptics, 14);
                    // Header actions in any active game
                    if !matches!(game, ActiveGame::Menu) && y < 52.0 {
                        if x < 92.0 {
                            game = ActiveGame::Menu;
                        } else if x > w - 88.0 {
                            game = match game {
                                ActiveGame::Snake(_) => ActiveGame::Snake(SnakeGame::new(&mut rng)),
                                ActiveGame::G2048(_) => ActiveGame::G2048(Game2048::new(&mut rng)),
                                ActiveGame::Flappy(_) => ActiveGame::Flappy(FlappyGame::new()),
                                ActiveGame::Dino(_) => ActiveGame::Dino(DinoGame::new()),
                                ActiveGame::Invaders(_) => ActiveGame::Invaders(SpaceInvaders::new()),
                                ActiveGame::InkSpill(_) => ActiveGame::InkSpill(InkSpillGame::new(&mut rng)),
                                ActiveGame::Menu => ActiveGame::Menu,
                            };
                        }
                        dirty = true;
                        continue;
                    }

                    match &mut game {
                        ActiveGame::Menu => {
                            if y < 54.0 && x < 92.0 {
                                sway_cmd("workspace number 1");
                            } else if y >= 70.0 && y < 508.0 {
                                let col = if x < w * 0.5 { 0 } else { 1 };
                                let row = (((y - 70.0) / 146.0).floor() as usize).min(2);
                                let idx = row * 2 + col;
                                if idx < 6 {
                                    menu_sel = idx;
                                    game = launch_game(idx, &mut rng);
                                }
                            }
                            dirty = true;
                        }
                        ActiveGame::Snake(s) => {
                            if s.over {
                                *s = SnakeGame::new(&mut rng);
                            } else {
                                // Quadrant tap relative to board center
                                let cx = w * 0.5;
                                let cy = 300.0;
                                let dx = x - cx;
                                let dy = y - cy;
                                if dx.abs() > dy.abs() {
                                    s.set_dir(if dx > 0.0 { (1, 0) } else { (-1, 0) });
                                } else {
                                    s.set_dir(if dy > 0.0 { (0, 1) } else { (0, -1) });
                                }
                            }
                            dirty = true;
                        }
                        ActiveGame::G2048(g) => {
                            if g.over {
                                *g = Game2048::new(&mut rng);
                            } else if y > h - 96.0 {
                                // Bottom D-pad buttons: Left | Up | Down | Right
                                let bw = w / 4.0;
                                let d = if x < bw {
                                    0
                                } else if x < bw * 2.0 {
                                    2
                                } else if x < bw * 3.0 {
                                    3
                                } else {
                                    1
                                };
                                g.move_dir(d, &mut rng, &mut scores, prefs.haptics);
                            } else {
                                let cx = w * 0.5;
                                let cy = 286.0;
                                let dx = x - cx;
                                let dy = y - cy;
                                let d = if dx.abs() > dy.abs() {
                                    if dx > 0.0 { 1 } else { 0 }
                                } else if dy > 0.0 {
                                    3
                                } else {
                                    2
                                };
                                g.move_dir(d, &mut rng, &mut scores, prefs.haptics);
                            }
                            dirty = true;
                        }
                        ActiveGame::Flappy(f) => {
                            if f.over {
                                *f = FlappyGame::new();
                            } else {
                                f.flap(prefs.haptics);
                            }
                            dirty = true;
                        }
                        ActiveGame::Dino(d) => {
                            if d.over {
                                *d = DinoGame::new();
                            } else {
                                d.jump(prefs.haptics);
                            }
                            dirty = true;
                        }
                        ActiveGame::Invaders(inv) => {
                            if inv.over {
                                *inv = SpaceInvaders::new();
                            } else if y > h - 84.0 {
                                if x < w * 0.34 {
                                    inv.move_player(-34.0);
                                } else if x > w * 0.66 {
                                    inv.move_player(34.0);
                                } else {
                                    inv.fire(prefs.haptics);
                                }
                            } else {
                                inv.fire(prefs.haptics);
                            }
                            dirty = true;
                        }
                        ActiveGame::InkSpill(ink) => {
                            if ink.over || ink.won {
                                *ink = InkSpillGame::new(&mut rng);
                            } else if y >= h - 108.0 {
                                let sw = (w - 24.0) / 6.0;
                                let ci = (((x - 12.0) / sw).floor() as i32).clamp(0, 5) as usize;
                                ink.cursor = ci;
                                ink.flood(ci as u8, &mut scores, prefs.haptics);
                            }
                            dirty = true;
                        }
                    }
                }
                _ => {}
            }
        }

        // Simulation step
        let stepped = match &mut game {
            ActiveGame::Snake(s) => s.tick(&mut rng, &mut scores, prefs.haptics),
            ActiveGame::Flappy(f) => f.tick(&mut rng, &mut scores, prefs.haptics),
            ActiveGame::Dino(d) => d.tick(&mut rng, &mut scores, prefs.haptics),
            ActiveGame::Invaders(inv) => inv.tick(&mut rng, &mut scores, prefs.haptics),
            _ => false,
        };
        if stepped {
            dirty = true;
        }

        if last_pref_check.elapsed() >= Duration::from_secs(2) {
            last_pref_check = Instant::now();
            let np = Prefs::load();
            if np != prefs {
                prefs = np;
                dirty = true;
            }
        }

        if dirty {
            let th = prefs.theme_colors();
            canvas.resize(win.state.width, win.state.height);
            match &game {
                ActiveGame::Menu => draw_menu(&mut canvas, &mut fonts, &th, &scores, menu_sel),
                ActiveGame::Snake(s) => draw_snake(&mut canvas, &mut fonts, &th, s, scores.snake),
                ActiveGame::G2048(g) => draw_2048(&mut canvas, &mut fonts, &th, g, scores.g2048),
                ActiveGame::Flappy(f) => draw_flappy(&mut canvas, &mut fonts, &th, f, scores.flappy),
                ActiveGame::Dino(d) => draw_dino(&mut canvas, &mut fonts, &th, d, scores.dino),
                ActiveGame::Invaders(inv) => draw_invaders(&mut canvas, &mut fonts, &th, inv, scores.invaders),
                ActiveGame::InkSpill(ink) => draw_inkspill(&mut canvas, &mut fonts, &th, ink, scores.inkspill_wins),
            }
            win.present(&canvas);
            dirty = false;
        }
    }
}

// =========================================================================
// Drawing Functions (100% Theme-Synced)
// =========================================================================

fn draw_game_header(c: &mut Canvas, fonts: &mut FontCache, th: &Theme, title: &str, stat: &str) {
    let w = c.w as f32;
    c.fill_rect(0.0, 0.0, w, 52.0, th.bar_bg);
    c.fill_rect(0.0, 51.0, w, th.border_w, th.border);
    c.fill_rrect(10.0, 9.0, 76.0, 34.0, th.radius_sm, th.surface_hi);
    c.stroke_rrect(10.0, 9.0, 76.0, 34.0, th.radius_sm, 1.0, th.border);
    c.draw_text_centered(fonts, "< Menu", 48.0, 31.0, 13.0, true, th.text);

    c.draw_text_centered(fonts, title, w * 0.5, 24.0, 15.5, true, th.accent);
    c.draw_text_centered(fonts, stat, w * 0.5, 43.0, 12.0, true, th.muted);

    c.fill_rrect(w - 80.0, 9.0, 70.0, 34.0, th.radius_sm, th.surface_hi);
    c.stroke_rrect(w - 80.0, 9.0, 70.0, 34.0, th.radius_sm, 1.0, th.border);
    c.draw_text_centered(fonts, "Reset", w - 45.0, 31.0, 13.0, true, th.text);
}

fn draw_menu(c: &mut Canvas, fonts: &mut FontCache, th: &Theme, scores: &HighScores, sel: usize) {
    let w = c.w as f32;
    let h = c.h as f32;
    c.clear(th.bg);

    // Header
    c.fill_rect(0.0, 0.0, w, 54.0, th.bar_bg);
    c.fill_rect(0.0, 53.0, w, th.border_w, th.border);
    c.fill_rrect(10.0, 10.0, 76.0, 34.0, th.radius_sm, th.surface_hi);
    c.stroke_rrect(10.0, 10.0, 76.0, 34.0, th.radius_sm, 1.0, th.border);
    c.draw_text_centered(fonts, "< Home", 48.0, 32.0, 13.0, true, th.text);
    c.draw_text_centered(fonts, "Arcade Games", w * 0.5, 33.0, 18.0, true, th.accent);
    c.draw_text_right(fonts, "6 Games", w - 14.0, 32.0, 12.0, true, th.muted);

    let cw = (w - 36.0) / 2.0;
    let ch = 134.0;
    let bests = [
        format!("Best: {}", scores.snake),
        format!("Best: {}", scores.g2048),
        format!("Best: {}", scores.flappy),
        format!("Best: {}", scores.dino),
        format!("Best: {}", scores.invaders),
        format!("Wins: {}", scores.inkspill_wins),
    ];
    let badges = [th.ok, th.accent, th.info, th.accent, th.danger, th.purple];

    for (i, (name, sub, hint)) in GAME_CARDS.iter().enumerate() {
        let col = i % 2;
        let row = i / 2;
        let rx = 12.0 + (col as f32) * (cw + 12.0);
        let ry = 70.0 + (row as f32) * (ch + 12.0);
        let is_sel = i == sel;

        c.fill_rrect(rx, ry, cw, ch, th.radius, if is_sel { th.surface_hi } else { th.surface });
        c.stroke_rrect(
            rx,
            ry,
            cw,
            ch,
            th.radius,
            if is_sel { 2.5 } else { th.border_w },
            if is_sel { th.accent } else { th.border },
        );

        // Key number pill + accent bar
        c.fill_rrect(rx + 10.0, ry + 10.0, 26.0, 24.0, 6.0, badges[i]);
        c.draw_text_centered(fonts, &format!("{}", i + 1), rx + 23.0, ry + 27.0, 13.0, true, Rgba(12, 14, 18, 255));
        c.draw_text_right(fonts, &bests[i], rx + cw - 12.0, ry + 27.0, 12.0, true, badges[i]);

        c.draw_text(fonts, name, rx + 12.0, ry + 66.0, 19.0, true, th.text);
        c.draw_text(fonts, sub, rx + 12.0, ry + 90.0, 12.5, false, th.muted);
        c.draw_text(fonts, hint, rx + 12.0, ry + 116.0, 11.5, true, th.accent);
    }

    // Attribution footer (MIT License)
    c.fill_rect(0.0, h - 46.0, w, 46.0, th.bar_bg);
    c.fill_rect(0.0, h - 46.0, w, 1.0, th.border);
    c.draw_text_centered(
        fonts,
        "Ported from lframosferreira/bevy-games (MIT)",
        w * 0.5,
        h - 27.0,
        12.0,
        true,
        th.muted,
    );
    c.draw_text_centered(
        fonts,
        "D-pad + Enter or keys 1-6 to play",
        w * 0.5,
        h - 10.0,
        11.0,
        false,
        th.accent,
    );
}

fn draw_gameover_banner(c: &mut Canvas, fonts: &mut FontCache, th: &Theme, title: &str, msg: &str) {
    let w = c.w as f32;
    let h = c.h as f32;
    c.fill_rrect(44.0, h * 0.40, w - 88.0, 116.0, th.radius, Rgba(12, 16, 24, 232));
    c.stroke_rrect(44.0, h * 0.40, w - 88.0, 116.0, th.radius, 2.5, th.accent);
    c.draw_text_centered(fonts, title, w * 0.5, h * 0.40 + 42.0, 22.0, true, th.accent);
    c.draw_text_centered(fonts, msg, w * 0.5, h * 0.40 + 74.0, 14.0, true, Rgba(240, 244, 250, 255));
    c.draw_text_centered(fonts, "Enter or Tap to restart", w * 0.5, h * 0.40 + 100.0, 12.0, false, th.muted);
}

fn draw_snake(c: &mut Canvas, fonts: &mut FontCache, th: &Theme, s: &SnakeGame, best: u32) {
    let w = c.w as f32;
    c.clear(th.bg);
    draw_game_header(c, fonts, th, "Snake", &format!("Score: {}  |  Best: {}", s.score, best));

    let cell = 27.0f32;
    let bw = cell * (SNAKE_W as f32);
    let bh = cell * (SNAKE_H as f32);
    let ox = ((w - bw) * 0.5).floor();
    let oy = 68.0f32;

    c.fill_rrect(ox - 4.0, oy - 4.0, bw + 8.0, bh + 8.0, th.radius_sm, th.surface);
    c.stroke_rrect(ox - 4.0, oy - 4.0, bw + 8.0, bh + 8.0, th.radius_sm, 2.0, th.border);

    // Food
    let fx = ox + (s.food.0 as f32) * cell + cell * 0.5;
    let fy = oy + (s.food.1 as f32) * cell + cell * 0.5;
    c.fill_circle(fx, fy, cell * 0.38, th.danger);

    // Snake body
    for (i, &(gx, gy)) in s.body.iter().enumerate() {
        let sx = ox + (gx as f32) * cell + 2.0;
        let sy = oy + (gy as f32) * cell + 2.0;
        let col = if i == 0 { th.accent } else { th.ok };
        c.fill_rrect(sx, sy, cell - 4.0, cell - 4.0, 5.0, col);
    }

    if s.over {
        draw_gameover_banner(c, fonts, th, "GAME OVER", &format!("Final Score: {}", s.score));
    }
}

fn tile_2048_color(v: u32, th: &Theme) -> (Rgba, Rgba) {
    let dark = Rgba(24, 28, 36, 255);
    let light = Rgba(250, 252, 255, 255);
    match v {
        0 => (th.surface, th.muted),
        2 => (Rgba(238, 228, 218, 255), dark),
        4 => (Rgba(237, 224, 200, 255), dark),
        8 => (Rgba(242, 177, 121, 255), light),
        16 => (Rgba(245, 149, 99, 255), light),
        32 => (Rgba(246, 124, 95, 255), light),
        64 => (Rgba(246, 94, 59, 255), light),
        128 => (Rgba(237, 207, 114, 255), dark),
        256 => (Rgba(237, 204, 97, 255), dark),
        512 => (Rgba(237, 200, 80, 255), dark),
        1024 => (Rgba(237, 197, 63, 255), dark),
        _ => (th.accent, th.accent_fg),
    }
}

fn draw_2048(c: &mut Canvas, fonts: &mut FontCache, th: &Theme, g: &Game2048, best: u32) {
    let w = c.w as f32;
    let h = c.h as f32;
    c.clear(th.bg);
    draw_game_header(c, fonts, th, "2048", &format!("Score: {}  |  Best: {}", g.score, best));

    let board_s = (w - 32.0).min(436.0);
    let ox = (w - board_s) * 0.5;
    let oy = 76.0;
    let gap = 10.0;
    let cell = (board_s - gap * 5.0) / 4.0;

    c.fill_rrect(ox, oy, board_s, board_s, th.radius, th.surface_hi);
    c.stroke_rrect(ox, oy, board_s, board_s, th.radius, 2.0, th.border);

    for r in 0..4 {
        for col in 0..4 {
            let v = g.grid[r][col];
            let tx = ox + gap + (col as f32) * (cell + gap);
            let ty = oy + gap + (r as f32) * (cell + gap);
            let (bg, fg) = tile_2048_color(v, th);
            c.fill_rrect(tx, ty, cell, cell, th.radius_sm, bg);
            if v > 0 {
                let s = v.to_string();
                let sz = if v >= 1024 { 24.0 } else if v >= 128 { 28.0 } else { 32.0 };
                c.draw_text_centered(fonts, &s, tx + cell * 0.5, ty + cell * 0.62, sz, true, fg);
            }
        }
    }

    // Touch D-pad bar at bottom
    let bw = (w - 28.0) / 4.0;
    for (i, lbl) in ["< Left", "^ Up", "v Down", "Right >"].iter().enumerate() {
        let bx = 10.0 + (i as f32) * (bw + 2.5);
        c.fill_rrect(bx, h - 68.0, bw, 48.0, th.radius_sm, th.surface_hi);
        c.stroke_rrect(bx, h - 68.0, bw, 48.0, th.radius_sm, 1.0, th.border);
        c.draw_text_centered(fonts, lbl, bx + bw * 0.5, h - 38.0, 13.0, true, th.text);
    }

    if g.over {
        draw_gameover_banner(c, fonts, th, "NO MOVES", &format!("Score: {}", g.score));
    } else if g.won {
        c.draw_text_centered(fonts, "2048 REACHED! Keep going!", w * 0.5, oy + board_s + 24.0, 14.0, true, th.ok);
    }
}

fn draw_flappy(c: &mut Canvas, fonts: &mut FontCache, th: &Theme, f: &FlappyGame, best: u32) {
    let w = c.w as f32;
    let h = c.h as f32;
    c.clear(th.bg);
    draw_game_header(c, fonts, th, "Flappy", &format!("Score: {}  |  Best: {}", f.score, best));

    let ground_y = 510.0f32;
    let gap_h = 138.0f32;
    let pipe_w = 56.0f32;

    // Pipes
    for p in &f.pipes {
        let top_h = (p.gap_y - gap_h * 0.5 - 52.0).max(0.0);
        c.fill_rrect(p.x, 52.0, pipe_w, top_h, 4.0, th.ok);
        let bot_y = p.gap_y + gap_h * 0.5;
        let bot_h = (ground_y - bot_y).max(0.0);
        c.fill_rrect(p.x, bot_y, pipe_w, bot_h, 4.0, th.ok);
    }

    // Ground
    c.fill_rect(0.0, ground_y, w, h - ground_y, th.surface_hi);
    c.fill_rect(0.0, ground_y, w, 3.0, th.accent);

    // Bird
    c.fill_circle(128.0, f.bird_y, 15.0, th.accent);
    c.fill_circle(134.0, f.bird_y - 4.0, 4.0, Rgba(255, 255, 255, 255));
    c.fill_circle(135.0, f.bird_y - 4.0, 2.0, Rgba(15, 18, 24, 255));

    if !f.started {
        c.draw_text_centered(fonts, "Press Enter or Tap to Flap!", w * 0.5, 360.0, 17.0, true, th.text);
    }
    if f.over {
        draw_gameover_banner(c, fonts, th, "CRASHED", &format!("Score: {}  |  Best: {}", f.score, best));
    }
}

fn draw_dino(c: &mut Canvas, fonts: &mut FontCache, th: &Theme, d: &DinoGame, best: u32) {
    let w = c.w as f32;
    let h = c.h as f32;
    c.clear(th.bg);
    draw_game_header(c, fonts, th, "Dino Run", &format!("Score: {}  |  Best: {}", d.score, best));

    let ground_y = 430.0f32;
    c.fill_rect(0.0, ground_y, w, h - ground_y, th.surface);
    c.fill_rect(0.0, ground_y, w, 3.0, th.border);

    // Scrolling ground dashes
    let off = (d.dist as i32) % 60;
    for i in -1..10 {
        let gx = (i * 60 - off) as f32;
        c.fill_rect(gx, ground_y + 18.0, 24.0, 3.0, th.muted);
    }

    // Cacti
    for ca in &d.cacti {
        c.fill_rrect(ca.x, ground_y - ca.h, ca.w, ca.h, 5.0, th.ok);
    }

    // Dino character
    let dy = ground_y - d.dino_y - 44.0;
    c.fill_rrect(72.0, dy, 34.0, 44.0, 8.0, th.accent);
    c.fill_circle(96.0, dy + 12.0, 4.0, th.bg);

    c.draw_text_centered(
        fonts,
        "Up / Enter / Tap: Jump    |    Down: Fast Drop",
        w * 0.5,
        ground_y + 62.0,
        12.5,
        false,
        th.muted,
    );

    if d.over {
        draw_gameover_banner(c, fonts, th, "GAME OVER", &format!("Score: {}  |  Best: {}", d.score, best));
    }
}

fn draw_invaders(c: &mut Canvas, fonts: &mut FontCache, th: &Theme, inv: &SpaceInvaders, best: u32) {
    let w = c.w as f32;
    let h = c.h as f32;
    c.clear(th.bg);
    draw_game_header(
        c,
        fonts,
        th,
        &format!("Invaders W{}", inv.wave),
        &format!("Score: {}  Best: {}  Lives: {}", inv.score, best, inv.lives),
    );

    let row_cols = [th.danger, th.accent, th.info, th.ok];
    for a in &inv.aliens {
        if !a.alive {
            continue;
        }
        let col = row_cols[(a.row as usize) % 4];
        c.fill_rrect(a.x - 16.0, a.y - 11.0, 32.0, 22.0, 6.0, col);
        c.fill_rect(a.x - 9.0, a.y - 4.0, 5.0, 5.0, th.bg);
        c.fill_rect(a.x + 4.0, a.y - 4.0, 5.0, 5.0, th.bg);
    }

    // Player shots
    for &(sx, sy) in &inv.shots {
        c.fill_rect(sx - 2.0, sy - 10.0, 4.0, 14.0, th.accent);
    }

    // Alien bombs
    for &(bx, by) in &inv.bombs {
        c.fill_circle(bx, by, 4.5, th.danger);
    }

    // Player cannon
    c.fill_rrect(inv.player_x - 22.0, 484.0, 44.0, 18.0, 5.0, th.info);
    c.fill_rrect(inv.player_x - 5.0, 472.0, 10.0, 14.0, 3.0, th.accent);

    // Touch controls footer
    let bw = (w - 36.0) / 3.0;
    for (i, lbl) in ["< Left", "FIRE", "Right >"].iter().enumerate() {
        let bx = 12.0 + (i as f32) * (bw + 6.0);
        let bg = if i == 1 { th.accent } else { th.surface_hi };
        let fg = if i == 1 { th.accent_fg } else { th.text };
        c.fill_rrect(bx, h - 64.0, bw, 48.0, th.radius_sm, bg);
        c.draw_text_centered(fonts, lbl, bx + bw * 0.5, h - 34.0, 14.0, true, fg);
    }

    if inv.over {
        draw_gameover_banner(c, fonts, th, "INVADED!", &format!("Score: {}  |  Wave {}", inv.score, inv.wave));
    }
}

fn draw_inkspill(c: &mut Canvas, fonts: &mut FontCache, th: &Theme, ink: &InkSpillGame, wins: u32) {
    let w = c.w as f32;
    let h = c.h as f32;
    c.clear(th.bg);
    draw_game_header(
        c,
        fonts,
        th,
        "InkSpill",
        &format!("Moves: {}/{}  |  Wins: {}", ink.moves, INK_MAX_MOVES, wins),
    );

    let board_s = (w - 40.0).min(410.0);
    let ox = (w - board_s) * 0.5;
    let oy = 70.0;
    let cell = board_s / (INK_N as f32);

    c.fill_rrect(ox - 4.0, oy - 4.0, board_s + 8.0, board_s + 8.0, th.radius_sm, th.surface_hi);
    for r in 0..INK_N {
        for col in 0..INK_N {
            let ci = (ink.board[r][col] as usize).min(5);
            c.fill_rect(
                ox + (col as f32) * cell,
                oy + (r as f32) * cell,
                cell + 0.5,
                cell + 0.5,
                INK_PALETTE[ci],
            );
        }
    }
    c.stroke_rrect(ox - 4.0, oy - 4.0, board_s + 8.0, board_s + 8.0, th.radius_sm, 2.0, th.border);

    // 6 color palette swatches at bottom (keys 1-6 or D-pad + Enter or tap)
    let sw = (w - 24.0) / 6.0;
    let sy = h - 92.0;
    for (i, &col) in INK_PALETTE.iter().enumerate() {
        let bx = 12.0 + (i as f32) * sw + 4.0;
        let sel = i == ink.cursor;
        c.fill_rrect(bx, sy, sw - 8.0, 56.0, th.radius_sm, col);
        c.stroke_rrect(
            bx,
            sy,
            sw - 8.0,
            56.0,
            th.radius_sm,
            if sel { 3.5 } else { 1.5 },
            if sel { th.accent } else { th.border },
        );
        c.draw_text_centered(
            fonts,
            &format!("{}", i + 1),
            bx + (sw - 8.0) * 0.5,
            sy + 34.0,
            16.0,
            true,
            Rgba(12, 16, 24, 255),
        );
    }
    c.draw_text_centered(
        fonts,
        "Fill entire board from top-left! Keys 1-6 or Tap",
        w * 0.5,
        h - 16.0,
        12.0,
        false,
        th.muted,
    );

    if ink.won {
        draw_gameover_banner(c, fonts, th, "BOARD CLEARED!", &format!("Solved in {} moves!", ink.moves));
    } else if ink.over {
        draw_gameover_banner(c, fonts, th, "OUT OF MOVES", "Try again to flood the board");
    }
}
