//! Place It: Place, Breaking and Disappear animations for blocks.
//! Keyframes come from the player's own Blockbench file.
use mod_api::{
    self, ClientHost, ClientMiningPredictEvent, ColorResolver, Identifier, RegistrationContext,
    StandaloneModelsEvent, Flow, HostSide, Hooks, LightCoords, LightLayer,
    ModelInstance, Overlay, RightClickBlockEvent,
    SubmitCustomGeometryEvent,
};
use std::sync::Mutex;
use std::time::Instant;

/// (seconds, [x, y, z]); linear between keys.
type Keys = &'static [(f32, [f32; 3])];

/// Position in pixels, rotation in degrees about Y, scale.
struct Clip {
    length: f32,
    position: Keys,
    rotation: Keys,
    scale: Keys,
}

// Place and Breaking play over the real block, so their scale stays above 1 and
// their movement is a quarter or less of the authored one.
const PLACE: Clip = Clip {
    length: 0.417,
    position: &[
        (0.0, [0.0, -1.0, 0.0]),
        (0.125, [0.0, 1.15, 0.0]),
        (0.208, [0.0, 1.25, 0.0]),
        (0.292, [0.0, -0.25, 0.0]),
        (0.333, [0.0, 0.12, 0.0]),
        (0.375, [0.0, 0.0, 0.0]),
    ],
    rotation: &[
        (0.0, [0.0, 22.75, 0.0]),
        (0.083, [0.0, 8.6, 0.0]),
        (0.125, [0.0, 2.8, 0.0]),
        (0.208, [0.0, 1.3, 0.0]),
        (0.292, [0.0, -0.25, 0.0]),
        (0.375, [0.0, 0.0, 0.0]),
    ],
    scale: &[
        (0.0, [1.3, 1.3, 1.3]),
        (0.083, [1.2, 1.2, 1.2]),
        (0.125, [1.15, 1.15, 1.15]),
        (0.208, [1.08, 1.08, 1.08]),
        (0.292, [1.12, 1.01, 1.12]),
        (0.333, [1.01, 1.08, 1.01]),
        (0.375, [1.01, 1.01, 1.01]),
    ],
};

const BREAKING: Clip = Clip {
    length: 0.333,
    position: &[
        (0.0, [0.0, 0.0, 0.0]),
        (0.125, [0.0, 0.5, 0.0]),
        (0.208, [0.0, 0.0, 0.0]),
        (0.25, [0.0, -0.25, 0.0]),
        (0.292, [0.0, 0.0, 0.0]),
    ],
    rotation: &[
        (0.0, [0.0, 9.4, 0.0]),
        (0.125, [0.0, -5.6, 0.0]),
        (0.208, [0.0, 1.9, 0.0]),
        (0.25, [0.0, -1.9, 0.0]),
        (0.292, [0.0, 0.0, 0.0]),
    ],
    scale: &[
        (0.0, [1.12, 1.05, 1.08]),
        (0.125, [1.01, 1.12, 1.01]),
        (0.208, [1.05, 1.05, 1.05]),
        (0.25, [1.08, 1.01, 1.08]),
        (0.292, [1.05, 1.05, 1.05]),
    ],
};

/// Exactly as authored: the real block is already gone.
const DISAPPEAR: Clip = Clip {
    length: 0.375,
    position: &[
        (0.0, [0.0, 0.0, 0.0]),
        (0.083, [0.0, 2.0, 0.0]),
        (0.25, [0.0, -3.0, 0.0]),
    ],
    rotation: &[
        (0.0, [0.0, -2.5, 0.0]),
        (0.083, [0.0, 2.5, 0.0]),
        (0.25, [0.0, -212.5, 0.0]),
    ],
    scale: &[
        (0.0, [0.9, 0.9, 0.9]),
        (0.083, [1.2, 1.2, 1.2]),
        (0.25, [0.0, 0.0, 0.0]),
    ],
};

/// Most one-off animations drawn at once.
const MAX_GHOSTS: usize = 32;
/// Mining counts as stopped this long after the last prediction.
const MINING_GAP: f32 = 0.15;

struct Ghost {
    pos: [i32; 3],
    state: mod_api::BlockState,
    clip: &'static Clip,
    start: Instant,
}

struct Mining {
    pos: [i32; 3],
    state: mod_api::BlockState,
    start: Instant,
    seen: Instant,
}

/// A cell next to a right click that was empty then, so a block may appear in it.
struct Waiting {
    pos: [i32; 3],
    since: Instant,
}

#[derive(Default)]
struct State {
    mining: Option<Mining>,
    waiting: Vec<Waiting>,
    ghosts: Vec<Ghost>,
}

impl State {
    fn play(&mut self, pos: [i32; 3], state: mod_api::BlockState, clip: &'static Clip) {
        self.ghosts.retain(|ghost| ghost.pos != pos);
        if self.ghosts.len() < MAX_GHOSTS {
            self.ghosts.push(Ghost { pos, state, clip, start: Instant::now() });
        }
    }
}

#[derive(Default)]
struct Motion {
    state: Mutex<State>,
}

fn sample(keys: Keys, t: f32) -> [f32; 3] {
    let next = keys.iter().position(|key| key.0 > t).unwrap_or(keys.len());
    if next == 0 {
        return keys[0].1;
    }
    let (a, from) = keys[next - 1];
    let Some(&(b, to)) = keys.get(next) else {
        return from;
    };
    let f = (t - a) / (b - a);
    std::array::from_fn(|i| from[i] + (to[i] - from[i]) * f)
}

/// Row-major 3x4: scale, then turn about Y, about the block's centre, then move.
fn transform(clip: &Clip, t: f32) -> [f32; 12] {
    let p = sample(clip.position, t).map(|v| v / 16.0);
    let (sin, cos) = sample(clip.rotation, t)[1].to_radians().sin_cos();
    let [sx, sy, sz] = sample(clip.scale, t);
    let (a, b, c, d) = (cos * sx, sin * sz, -sin * sx, cos * sz);
    [
        a, 0.0, b, p[0] + 0.5 - 0.5 * (a + b),
        0.0, sy, 0.0, p[1] + 0.5 - 0.5 * sy,
        c, 0.0, d, p[2] + 0.5 - 0.5 * (c + d),
    ]
}

fn name_of(host: &dyn ClientHost, pos: [i32; 3]) -> Option<(mod_api::BlockState, bool)> {
    let block = block_at(host, pos)?;
    let empty = is_air(host, block)
        || host
            .block_state_string(block)
            .is_some_and(|name| name.starts_with("minecraft:water"));
    Some((block, empty))
}

fn draw(
    host: &dyn ClientHost,
    event: &mut SubmitCustomGeometryEvent<'_>,
    pos: [i32; 3],
    state: mod_api::BlockState,
    matrix: [f32; 12],
) {
    // A solid block's own cell is dark, so take the brightest of it and its neighbours.
    let light = host
        .local_player()
        .and_then(|player| player.entity().level(host))
        .map_or(LightCoords::FULL_BRIGHT, |level| {
            let read = |layer| {
                around(pos)
                    .into_iter()
                    .filter_map(|at| level.brightness(host, layer, at))
                    .max()
                    .unwrap_or(15) as u8
            };
            LightCoords::new(read(LightLayer::Block), read(LightLayer::Sky))
                .unwrap_or(LightCoords::FULL_BRIGHT)
        });
    for (model, color) in parts(host, state, pos) {
        // `tint` (third argument) only reaches faces with a tint index; `color` reaches all.
        let copy = ModelInstance::new(pos.map(f64::from), matrix, u32::MAX, light, Overlay::NONE)
            .with_color(color);
        let _ = event.draw.draw_model_instances(model, &[copy]);
    }
}

/// Alpha just under full picks the blended material, so empty texels stay empty
/// (the opaque one paints them in).
const SEE_THROUGH: u32 = 0xFE00_0000;
const WHITE: u32 = 0x00FF_FFFF;

enum Tint {
    None,
    Grass,
    Foliage,
    Fixed(u32),
}

fn tint_of(name: &str) -> Tint {
    match name.trim_start_matches("minecraft:") {
        "spruce_leaves" => Tint::Fixed(0x619961),
        "birch_leaves" => Tint::Fixed(0x80A755),
        "lily_pad" => Tint::Fixed(0x208030),
        "oak_leaves" | "jungle_leaves" | "acacia_leaves" | "dark_oak_leaves"
        | "mangrove_leaves" | "vine" => Tint::Foliage,
        "short_grass" | "tall_grass" | "fern" | "large_fern" | "potted_fern" | "sugar_cane"
        | "bush" => Tint::Grass,
        _ => Tint::None,
    }
}

/// The models that make up the ghost, each with its own colour.
fn parts(
    host: &dyn ClientHost,
    state: mod_api::BlockState,
    pos: [i32; 3],
) -> Vec<(mod_api::ModelRef, u32)> {
    let full = host.block_state_string(state).unwrap_or_default().to_string();
    let name = full.split('[').next().unwrap_or_default();
    let biome = |resolver| host.biome_tint(pos, resolver).map_or(WHITE, |c| c & WHITE);
    let assets = host.render_assets();

    // Grass block: dirt stays brown, only the top and the fringe take the biome colour.
    if name == "minecraft:grass_block" && !full.contains("snowy=true") {
        let load = |id| Identifier::parse(id).ok().and_then(|id| assets.model(&id).ok());
        if let (Some(dirt), Some(green)) = (
            load("place_it:block/grass_dirt"),
            load("place_it:block/grass_green"),
        ) {
            return vec![
                (dirt, SEE_THROUGH | WHITE),
                (green, SEE_THROUGH | biome(ColorResolver::Grass)),
            ];
        }
    }

    let color = match tint_of(name) {
        Tint::None => WHITE,
        Tint::Grass => biome(ColorResolver::Grass),
        Tint::Foliage => biome(ColorResolver::Foliage),
        Tint::Fixed(color) => color,
    };
    match assets.block_state_model(state) {
        Ok(model) => vec![(model, SEE_THROUGH | color)],
        Err(_) => Vec::new(),
    }
}

fn around([x, y, z]: [i32; 3]) -> [[i32; 3]; 7] {
    [
        [x, y, z],
        [x + 1, y, z],
        [x - 1, y, z],
        [x, y + 1, z],
        [x, y - 1, z],
        [x, y, z + 1],
        [x, y, z - 1],
    ]
}

fn is_air(host: &dyn ClientHost, block: mod_api::BlockState) -> bool {
    host.block_state_string(block).is_some_and(|name| {
        matches!(&*name, "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air")
    })
}

fn block_at(host: &dyn ClientHost, pos: [i32; 3]) -> Option<mod_api::BlockState> {
    host.local_player()?
        .entity()
        .level(host)?
        .block_state(host, pos)
}

#[mod_api::sunrise_mod]
impl Hooks for Motion {
    fn standalone_models(&self, _context: &RegistrationContext, event: &mut StandaloneModelsEvent<'_>) {
        event.register_model("place_it:block/grass_dirt");
        event.register_model("place_it:block/grass_green");
    }

    fn right_click_block(&self, side: HostSide<'_>, event: &mut RightClickBlockEvent<'_>) -> Flow {
        let HostSide::Client(host) = side else {
            return Flow::Continue;
        };
        let Ok(mut state) = self.state.lock() else {
            return Flow::Continue;
        };
        for pos in around(event.click.pos) {
            if name_of(host, pos).is_some_and(|(_, empty)| empty) {
                state.waiting.retain(|cell| cell.pos != pos);
                state.waiting.push(Waiting { pos, since: Instant::now() });
            }
        }
        Flow::Continue
    }

    fn client_mining_predict(
        &self,
        host: &dyn ClientHost,
        event: &mut ClientMiningPredictEvent,
    ) -> Flow {
        let pos = event.prediction.pos;
        if let (Some((block, false)), Ok(mut state)) = (name_of(host, pos), self.state.lock()) {
            let now = Instant::now();
            let start = state
                .mining
                .as_ref()
                .filter(|m| m.pos == pos && m.seen.elapsed().as_secs_f32() < MINING_GAP)
                .map_or(now, |m| m.start);
            state.mining = Some(Mining { pos, state: block, start, seen: now });
        }
        Flow::Continue
    }

    fn submit_custom_geometry(&self, host: &dyn ClientHost, event: &mut SubmitCustomGeometryEvent<'_>) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };

        // Placed: a cell that was empty at the click now holds a block.
        let mut placed = Vec::new();
        state.waiting.retain(|cell| match name_of(host, cell.pos) {
            Some((block, false)) => {
                placed.push((cell.pos, block));
                false
            }
            _ => cell.since.elapsed().as_secs_f32() < 0.5,
        });
        for (pos, block) in placed {
            state.play(pos, block, &PLACE);
        }

        // Broken: the block being mined is gone.
        if let Some(m) = &state.mining {
            let (pos, block, seen) = (m.pos, m.state, m.seen);
            if name_of(host, pos).is_some_and(|(_, empty)| empty) {
                state.play(pos, block, &DISAPPEAR);
                state.mining = None;
            } else if seen.elapsed().as_secs_f32() > 1.0 {
                state.mining = None;
            }
        }

        state
            .ghosts
            .retain(|g| g.start.elapsed().as_secs_f32() < g.clip.length);
        let mining = state
            .mining
            .as_ref()
            .filter(|m| m.seen.elapsed().as_secs_f32() < MINING_GAP);
        if let Some(m) = mining {
            let t = m.start.elapsed().as_secs_f32() % BREAKING.length;
            draw(host, event, m.pos, m.state, transform(&BREAKING, t));
        }
        for g in &state.ghosts {
            // Breaking takes over a block that is still playing Place.
            if mining.is_some_and(|m| m.pos == g.pos) {
                continue;
            }
            let t = g.start.elapsed().as_secs_f32();
            draw(host, event, g.pos, g.state, transform(g.clip, t));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_tinted_blocks_are_tinted() {
        assert!(matches!(tint_of("minecraft:short_grass"), Tint::Grass));
        assert!(matches!(tint_of("minecraft:cherry_leaves"), Tint::None));
        assert!(matches!(tint_of("minecraft:dirt"), Tint::None));
    }

    #[test]
    fn keyframes_interpolate_and_clamp() {
        assert_eq!(sample(DISAPPEAR.position, 0.0), [0.0, 0.0, 0.0]);
        assert_eq!(sample(DISAPPEAR.position, 9.0), [0.0, -3.0, 0.0]);
        assert_eq!(sample(&[(0.0, [0.0; 3]), (1.0, [2.0; 3])], 0.5), [1.0; 3]);
        assert_eq!(transform(&DISAPPEAR, 0.3)[5], 0.0);
    }

    #[test]
    fn overlays_never_shrink_inside_the_real_block() {
        for clip in [&PLACE, &BREAKING] {
            assert!(clip.scale.iter().all(|key| key.1.iter().all(|s| *s > 1.0)));
        }
    }
}
