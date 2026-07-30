//! Товар-сборная посылка: две коробки разного размера, стянутые вместе
//! плёнкой/стяжкой — большая снизу, малая сверху со смещением.
//!
//! ```text
//!        ┌──────┐
//!        │ малая│        ← смещена к краю большой
//!   ┌────┴──────┴──┐
//!   │   большая    │
//!   └──────────────┘
//! ```
//!
//! Из-за смещённой малой коробки центр масс сдвинут от геометрического
//! центра большой — посылка кувыркается не так, как одиночная коробка, и
//! лёжа на боку опирается на обе коробки сразу (ступенчатый манифолд
//! контакта). Масса распределяется по объёмам, момент инерции — с
//! переносом по теореме Штейнера.
//!
//! Размещение штрих-кода: наклейка клеится на случайную **внешнюю** грань
//! любой из коробок — верх большой (он под малой лишь частично, но код
//! там могла бы заслонить малая коробка) и низ малой (прижат к большой)
//! исключаются.

use bevy::prelude::*;

use crate::composite::{spawn_composite_visual, CompositeBody, Primitive};
use crate::tovar::{
    barcode_from_candidates, planar_barcode_placement, Barcode, Face, RigidBody, Tovar,
};

/// Размер наклейки в долях сторон грани.
const BARCODE_FRACTION: Vec2 = Vec2::new(0.4, 0.3);
/// Минимальная абсолютная длина стороны наклейки.
const MIN_BARCODE_EDGE: f32 = 0.01;

/// Товар-сборная посылка. Центр масс — в начале локальных координат.
#[derive(Component)]
pub struct BundleTovar {
    shape: CompositeBody,
    barcode: Barcode,
    body: RigidBody,
}

impl BundleTovar {
    /// `big_half`/`small_half` — полуразмеры коробок, `offset` — смещение
    /// малой относительно центра большой в плоскости XZ (малая стоит на
    /// большой), `mass` — общая масса.
    pub fn new(big_half: Vec3, small_half: Vec3, offset: Vec2, mass: f32) -> Self {
        let shape = CompositeBody::new(
            mass,
            vec![
                (
                    Primitive::Cuboid {
                        center: Vec3::new(0.0, big_half.y, 0.0),
                        half: big_half,
                    },
                    "big",
                ),
                (
                    Primitive::Cuboid {
                        center: Vec3::new(
                            offset.x,
                            big_half.y * 2.0 + small_half.y,
                            offset.y,
                        ),
                        half: small_half,
                    },
                    "small",
                ),
            ],
        );

        let barcode = outer_face_barcode(&shape);
        Self {
            shape,
            barcode,
            body: RigidBody::default(),
        }
    }

    /// Сборная посылка стандартных пропорций.
    pub fn standard(mass: f32) -> Self {
        Self::new(
            Vec3::new(0.5, 0.22, 0.35),
            Vec3::new(0.28, 0.16, 0.22),
            Vec2::new(0.15, 0.0),
            mass,
        )
    }

    /// Создаёт сущность с визуальным представлением из примитивов Bevy.
    /// Материал корпуса товара.
    fn material() -> StandardMaterial {
        StandardMaterial {
            base_color: Color::srgb(0.78, 0.58, 0.36), // картон в плёнке
            perceptual_roughness: 0.75,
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

/// Штрих-код сборной посылки: случайная внешняя грань любой из коробок.
/// Верх большой (частично закрыт малой коробкой) и низ малой (прижат к
/// большой) — не кандидаты.
fn outer_face_barcode(shape: &CompositeBody) -> Barcode {
    let faces = shape.faces();
    let big = shape.face_range(0);
    let candidates: Vec<(usize, (Vec3, Vec2))> = big
        .clone()
        .chain(shape.face_range(1))
        .filter(|&i| {
            let hidden_big_top = big.contains(&i) && faces[i].normal.y > 0.5;
            let hidden_small_bottom = !big.contains(&i) && faces[i].normal.y < -0.5;
            !(hidden_big_top || hidden_small_bottom)
        })
        .filter_map(|i| {
            planar_barcode_placement(&faces[i], BARCODE_FRACTION, MIN_BARCODE_EDGE)
                .map(|p| (i, p))
        })
        .collect();
    barcode_from_candidates(candidates, faces)
}

impl Tovar for BundleTovar {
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
        "Сборная посылка"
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

    fn sample() -> BundleTovar {
        BundleTovar::standard(4.0)
    }

    #[test]
    fn barcode_on_outer_face_fully_inside() {
        rng::reseed(34);
        for _ in 0..100 {
            let bundle = sample();
            let barcode = bundle.barcode();
            let face = &bundle.faces()[barcode.face_index];
            // Скрытые грани — не кандидаты.
            let hidden = (face.name == "big" && face.normal.y > 0.5)
                || (face.name == "small" && face.normal.y < -0.5);
            assert!(!hidden, "код на скрытой грани {} {:?}", face.name, face.normal);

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
    fn com_shifted_towards_small_box() {
        // Малая коробка смещена в +X: после переноса центра масс в ноль
        // дальний край большой коробки (−X) дальше от нуля, чем ближний.
        let bundle = sample();
        let plus = bundle.support(Vec3::X).x;
        let minus = bundle.support(Vec3::NEG_X).x.abs();
        assert!(
            minus > plus + 1e-3,
            "центр масс не смещён: +X={plus}, −X={minus}"
        );
    }

    #[test]
    fn support_spans_stacked_height() {
        let bundle = sample();
        let height = bundle.support(Vec3::Y).y - bundle.support(Vec3::NEG_Y).y;
        // 0.44 (большая) + 0.32 (малая).
        assert!((height - 0.76).abs() < 1e-4, "{height}");
    }
}
