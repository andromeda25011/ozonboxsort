//! Товар-лампа: составной объект из трёх примитивов — цилиндра
//! и двух параллелепипедов.
//!
//! ```text
//!        ┌─────────┐
//!        │  плафон │     ← параллелепипед сверху
//!        └─────────┘
//!             ║          ← стойка: тонкий цилиндр вдоль Y
//!             ║
//!      ┌─────────────┐
//!      │  основание  │   ← плоский широкий параллелепипед снизу
//!      └─────────────┘
//! ```
//!
//! Масса распределяется по примитивам пропорционально объёмам, момент
//! инерции — с переносом осей по теореме Штейнера, столкновения —
//! через опорную функцию составного тела (см. [`CompositeBody`]).
//!
//! Размещение штрих-кода у лампы своё: наклейка клеится на случайную
//! из четырёх **боковых граней основания** — они плоские, не заслонены
//! стойкой и плафоном, и наклейка гарантированно ложится целиком
//! внутри грани.

use bevy::prelude::*;

use crate::composite::{spawn_composite_visual, CompositeBody, Primitive};
use crate::tovar::{
    barcode_from_candidates, planar_barcode_placement, Barcode, Face, RigidBody, Tovar,
};

/// Размер наклейки в долях сторон грани основания.
const BARCODE_FRACTION: Vec2 = Vec2::new(0.55, 0.5);

/// Товар-лампа. Центр масс — в начале локальных координат.
#[derive(Component)]
pub struct LampTovar {
    shape: CompositeBody,
    barcode: Barcode,
    body: RigidBody,
}

impl LampTovar {
    /// `base_half` — полуразмеры основания, `stem_radius`/`stem_height` —
    /// стойка-цилиндр, `shade_half` — полуразмеры плафона, `mass` — общая
    /// масса. Примитивы ставятся друг на друга по оси Y.
    pub fn new(
        base_half: Vec3,
        stem_radius: f32,
        stem_height: f32,
        shade_half: Vec3,
        mass: f32,
    ) -> Self {
        let base_top = base_half.y * 2.0;
        let shape = CompositeBody::new(
            mass,
            vec![
                (
                    Primitive::Cuboid {
                        center: Vec3::new(0.0, base_half.y, 0.0),
                        half: base_half,
                    },
                    "base",
                ),
                (
                    Primitive::Cylinder {
                        center: Vec3::new(0.0, base_top + stem_height / 2.0, 0.0),
                        radius: stem_radius,
                        height: stem_height,
                    },
                    "stem",
                ),
                (
                    Primitive::Cuboid {
                        center: Vec3::new(0.0, base_top + stem_height + shade_half.y, 0.0),
                        half: shade_half,
                    },
                    "shade",
                ),
            ],
        );

        let barcode = base_side_barcode(&shape);
        Self {
            shape,
            barcode,
            body: RigidBody::default(),
        }
    }

    /// Лампа стандартных пропорций.
    pub fn standard(mass: f32) -> Self {
        Self::new(
            Vec3::new(0.45, 0.06, 0.35),
            0.05,
            0.7,
            Vec3::new(0.3, 0.18, 0.22),
            mass,
        )
    }

    /// Материал корпуса: лампа в зелёном металле.
    fn material() -> StandardMaterial {
        StandardMaterial {
            base_color: Color::srgb(0.35, 0.5, 0.4),
            perceptual_roughness: 0.5,
            metallic: 0.3,
            ..default()
        }
    }

    /// Создаёт сущность с визуальным представлением: параллелепипеды и
    /// цилиндр — примитивы Bevy, штрих-код — прямоугольники на основании.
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

/// Штрих-код лампы: случайная боковая грань основания (примитив 0),
/// наклейка целиком внутри грани.
fn base_side_barcode(shape: &CompositeBody) -> Barcode {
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

impl Tovar for LampTovar {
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
        "Лампа"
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

    #[test]
    fn barcode_on_base_side_fully_inside() {
        rng::reseed(21);
        for _ in 0..100 {
            let lamp = LampTovar::standard(3.0);
            let barcode = lamp.barcode();
            let face = &lamp.faces()[barcode.face_index];
            assert_eq!(face.name, "base");
            assert!(barcode.normal.y.abs() < 0.5, "боковая грань");

            // Углы наклейки внутри грани.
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
    fn transverse_inertia_exceeds_axial() {
        // Масса лампы растянута вдоль Y: поперечный момент (вокруг X)
        // с переносом по Штейнеру заметно больше осевого (вокруг Y).
        let lamp = LampTovar::standard(3.0);
        assert!(lamp.moment_of_inertia(Vec3::X) > 2.0 * lamp.moment_of_inertia(Vec3::Y));
    }

    #[test]
    fn support_spans_full_height() {
        let lamp = LampTovar::standard(3.0);
        let height = lamp.support(Vec3::Y).y - lamp.support(Vec3::NEG_Y).y;
        // 0.12 (основание) + 0.7 (стойка) + 0.36 (плафон).
        assert!((height - 1.18).abs() < 1e-4, "{height}");
        // По ширине опора — край основания.
        assert!((lamp.support(Vec3::X).x - 0.45).abs() < 1e-5);
    }
}
