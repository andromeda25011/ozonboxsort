//! Товар-канистра: корпус-параллелепипед и горлышко-цилиндр с крышкой,
//! смещённое к краю корпуса — как у настоящей канистры.
//!
//! ```text
//!        ▐█▌            ← горлышко с крышкой (цилиндр), у края
//!   ┌────────────┐
//!   │   корпус   │      ← параллелепипед
//!   └────────────┘
//! ```
//!
//! Едет по сортировке «как есть» (в плёнке): устойчиво стоит на дне,
//! лёжа на боку опирается на корпус и крышку горлышка одновременно.
//! Масса распределяется по объёмам (почти вся — в корпусе), момент
//! инерции — с переносом по теореме Штейнера.
//!
//! Размещение штрих-кода: наклейка клеится на случайную **боковую грань
//! корпуса** — они плоские и не заслонены горлышком; верх (горлышко) и
//! дно (канистра на нём стоит) — не кандидаты.

use bevy::prelude::*;

use crate::composite::{spawn_composite_visual, CompositeBody, Primitive};
use crate::tovar::{
    barcode_from_candidates, planar_barcode_placement, Barcode, Face, RigidBody, Tovar,
};

/// Размер наклейки в долях сторон грани корпуса.
const BARCODE_FRACTION: Vec2 = Vec2::new(0.5, 0.4);

/// Товар-канистра. Центр масс — в начале локальных координат.
#[derive(Component)]
pub struct CanisterTovar {
    shape: CompositeBody,
    barcode: Barcode,
    body: RigidBody,
}

impl CanisterTovar {
    /// `body_half` — полуразмеры корпуса, `neck_radius`/`neck_height` —
    /// горлышко-цилиндр (ставится на верх корпуса со смещением к краю
    /// +X), `mass` — общая масса.
    pub fn new(body_half: Vec3, neck_radius: f32, neck_height: f32, mass: f32) -> Self {
        // Горлышко у края, но целиком на крыше корпуса.
        let neck_x = (body_half.x - neck_radius * 2.0).max(0.0);
        let shape = CompositeBody::new(
            mass,
            vec![
                (
                    Primitive::Cuboid {
                        center: Vec3::new(0.0, body_half.y, 0.0),
                        half: body_half,
                    },
                    "body",
                ),
                (
                    Primitive::Cylinder {
                        center: Vec3::new(neck_x, body_half.y * 2.0 + neck_height / 2.0, 0.0),
                        radius: neck_radius,
                        height: neck_height,
                    },
                    "neck",
                ),
            ],
        );

        let barcode = body_side_barcode(&shape);
        Self {
            shape,
            barcode,
            body: RigidBody::default(),
        }
    }

    /// Канистра стандартных пропорций.
    pub fn standard(mass: f32) -> Self {
        Self::new(Vec3::new(0.32, 0.4, 0.2), 0.07, 0.12, mass)
    }

    /// Создаёт сущность с визуальным представлением из примитивов Bevy.
    /// Материал корпуса товара.
    fn material() -> StandardMaterial {
        StandardMaterial {
            base_color: Color::srgb(0.16, 0.32, 0.58), // синий пластик
            perceptual_roughness: 0.7,
            ..default()
        }
    }

    pub fn spawn(
        self,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
        transform: Transform,
    ) -> Entity {
        let root = commands
            .spawn((transform, Visibility::default()))
            .id();
        self.spawn_visual(root, commands, meshes, materials);
        commands.entity(root).insert(self);

        root
    }
}

/// Штрих-код канистры: случайная боковая грань корпуса (примитив 0).
fn body_side_barcode(shape: &CompositeBody) -> Barcode {
    let faces = shape.faces();
    let candidates: Vec<(usize, (Vec3, Vec2))> = shape
        .face_range(0)
        .filter(|&i| faces[i].normal.y.abs() < 0.5) // только боковые грани
        .filter_map(|i| {
            planar_barcode_placement(&faces[i], BARCODE_FRACTION, 0.01).map(|p| (i, p))
        })
        .collect();
    barcode_from_candidates(candidates, faces)
}

impl Tovar for CanisterTovar {
    fn faces(&self) -> &[Face] {
        self.shape.faces()
    }

    fn barcode(&self) -> &Barcode {
        &self.barcode
    }

    fn barcode_mut(&mut self) -> &mut Barcode {
        &mut self.barcode
    }

    fn mass(&self) -> f32 {
        self.shape.mass()
    }

    fn moment_of_inertia(&self, axis: Vec3) -> f32 {
        self.shape.moment_of_inertia(axis)
    }

    fn support(&self, dir: Vec3) -> Vec3 {
        self.shape.support(dir)
    }

    fn support_points(&self, dir: Vec3) -> Vec<Vec3> {
        self.shape.support_points(dir)
    }

    fn support_points_unfiltered(&self, dir: Vec3) -> Vec<Vec3> {
        self.shape.support_points_unfiltered(dir)
    }

    fn body(&self) -> &RigidBody {
        &self.body
    }

    fn body_mut(&mut self) -> &mut RigidBody {
        &mut self.body
    }

    fn name(&self) -> &'static str {
        "Канистра"
    }

    fn spawn_visual(
        &self,
        root: Entity,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
    ) {
        spawn_composite_visual(
            &self.shape,
            &self.barcode,
            Self::material(),
            root,
            commands,
            meshes,
            materials,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rng;

    fn sample() -> CanisterTovar {
        CanisterTovar::standard(3.5)
    }

    #[test]
    fn barcode_on_body_side_fully_inside() {
        rng::reseed(35);
        for _ in 0..100 {
            let canister = sample();
            let barcode = canister.barcode();
            let face = &canister.faces()[barcode.face_index];
            assert_eq!(face.name, "body");
            assert!(barcode.normal.y.abs() < 0.5, "боковая грань");

            let origin = face.vertices[0];
            let ea = face.vertices[1] - origin;
            let eb = face.vertices[3] - origin;
            let n = ea.cross(eb);
            let tangent = ea.normalize();
            let bit = face.normal.cross(tangent);
            for (sx, sy) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let corner = barcode.local_position
                    + tangent * (sx * barcode.size.x / 2.0)
                    + bit * (sy * barcode.size.y / 2.0);
                let rel = corner - origin;
                let u = rel.cross(eb).dot(n) / n.length_squared();
                let v = ea.cross(rel).dot(n) / n.length_squared();
                assert!((0.0..=1.0).contains(&u), "u={u}");
                assert!((0.0..=1.0).contains(&v), "v={v}");
            }
        }
    }

    #[test]
    fn support_spans_body_plus_neck() {
        let canister = sample();
        let height = canister.support(Vec3::Y).y - canister.support(Vec3::NEG_Y).y;
        // 0.8 (корпус) + 0.12 (горлышко).
        assert!((height - 0.92).abs() < 1e-4, "{height}");
        // Поперёк — корпус (горлышко целиком над крышей, не шире корпуса);
        // центр масс почти на оси: горлышко лёгкое.
        assert!((canister.support(Vec3::Z).z - 0.2).abs() < 1e-3);
        assert!((canister.support(Vec3::X).x - 0.32).abs() < 0.01);
    }

    #[test]
    fn neck_stays_within_body_roof() {
        // Горлышко (радиус + смещение) не выступает за край корпуса —
        // иначе канистра не могла бы ровно лежать на боку +X.
        let canister = sample();
        let (Primitive::Cylinder { center, radius, .. }, _) =
            &canister.shape.primitives()[1]
        else {
            panic!("примитив 1 — горлышко-цилиндр");
        };
        let body_edge = canister.support(Vec3::X).x;
        assert!(center.x + radius <= body_edge + 1e-4);
    }
}
